// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

//! eDMA transfers for i.MX9 devices.
//!
//! This module provides typed one-shot transfers, scatter-gather lists, and
//! allocation-free circular producer/consumer rings. Circular transfers use the eDMA major-loop address
//! adjustments (`SLAST`/`DLAST`) and half/major interrupts; no descriptor
//! allocation is required. Applications own clocks, RIF/TRDC setup, request
//! routing, interrupt vectors, and DMA-coherent memory placement.
//!
//! A channel is a peripheral singleton of its own, named `<CONTROLLER>_CH<n>`.
//! [`DmaChannel`] keeps that type, so a driver can require at compile time that
//! the channel serves its request; [`AnyDmaChannel`] forgets it, for the raw
//! `unsafe` API:
//!
//! ```ignore
//! let p = consortium_hal_imx9::init();
//! let mut channel = DmaChannel::new(p.DMA4_CH3, Irqs);
//! let transfer = pwm.write_dma(Ch0, &mut channel, &values);
//! ```
//!
//! # Typed requests
//!
//! Each driver module declares one trait per DMA request its peripheral raises
//! (`uart::TxDma<T>`, `timer::Dma<T, C>`, …). The generated `peripherals`
//! module implements them from the `consortium-data` signal database, on the
//! channels that can serve each request: every channel of eDMA4/eDMA5, which
//! route any request through a per-channel mux, but only channel `n` of eDMA3,
//! whose request `n` is wired to channel `n`. A channel of the wrong controller
//! therefore does not satisfy the trait.

use core::cell::Cell;
use core::future::{Future, poll_fn};
use core::marker::PhantomData;
use core::pin::Pin;
use core::sync::atomic::{AtomicPtr, AtomicU8, AtomicU32, AtomicUsize, Ordering, fence};
use core::task::{Context, Poll};

use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;

use crate::hal::line::Line;
use crate::hal::mode::{Async, Blocking};
use crate::hal::timeout::Timeout;
use crate::interrupt::typelevel::{Binding, Handler, Interrupt, InterruptSignal};

const CH_CSR_ERQ: u32 = 1 << 0;
const CH_CSR_EEI: u32 = 1 << 2;
const CH_CSR_DONE: u32 = 1 << 30;
const CH_CSR_ACTIVE: u32 = 1 << 31;
const CH_ES_ERR: u32 = 1 << 31;
const CH_INT_INT: u32 = 1 << 0;
const TCD_CSR_START: u16 = 1 << 0;
const TCD_CSR_INTMAJOR: u16 = 1 << 1;
const TCD_CSR_INTHALF: u16 = 1 << 2;
const TCD_CSR_DREQ: u16 = 1 << 3;
const TCD_CSR_ESG: u16 = 1 << 4;

const MODE_IDLE: u8 = 0;
const MODE_ONESHOT: u8 = 1;
const MODE_CIRCULAR: u8 = 2;
const LAYOUT_DMA3: u8 = 0;
const LAYOUT_DMA4: u8 = 1;
const LAYOUT_DMA5: u8 = 2;

/// Maximum major-loop count when channel linking is disabled.
pub const MAX_PERIPHERAL_TRANSFER: usize = 0x7fff;
/// Maximum byte count in one software-started minor loop.
pub const MAX_MEM_TRANSFER: usize = 0x3fff_ffff;

mod sealed {
    pub trait Sealed {}
    impl Sealed for u8 {}
    impl Sealed for u16 {}
    impl Sealed for u32 {}
}

/// An element type supported by eDMA.
pub trait DmaWord: sealed::Sealed + Copy + Default {
    #[doc(hidden)]
    const WIDTH_LOG2: u16;
}

impl DmaWord for u8 {
    const WIDTH_LOG2: u16 = 0;
}
impl DmaWord for u16 {
    const WIDTH_LOG2: u16 = 1;
}
impl DmaWord for u32 {
    const WIDTH_LOG2: u16 = 2;
}

/// eDMA controller class on which a peripheral request is available.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum DmaController {
    /// Always-on/secure eDMA3.
    Dma3,
    /// i.MX93 eDMA4.
    Dma4,
    /// i.MX95 eDMA5.
    Dma5,
}

/// Chip-selected eDMA request source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DmaRequest {
    controller: DmaController,
    source: u8,
}

impl DmaRequest {
    /// Construct a request selector.
    pub const fn new(controller: DmaController, source: u8) -> Self {
        Self { controller, source }
    }

    /// Required eDMA controller.
    pub const fn controller(self) -> DmaController {
        self.controller
    }

    /// Raw channel-mux request source.
    pub const fn source(self) -> u8 {
        self.source
    }
}

/// Arbitration priority for subsequent transfers on this channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum Priority {
    Low = 0,
    Medium = 2,
    High = 4,
    VeryHigh = 7,
}

/// Options applied when a transfer starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub struct TransferOptions {
    /// `None` retains the channel's platform-configured arbitration priority.
    pub priority: Option<Priority>,
}

/// DMA transfer error, carrying the raw `CH_ES` error status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Error {
    /// Raw channel error status.
    pub raw_es: u32,
}

/// Ring-buffer synchronization error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum RingError {
    /// Hardware DMA failure.
    Dma(Error),
    /// The producer lapped the consumer.
    Overrun,
    /// The consumer reached data not yet supplied by the producer.
    Underrun,
    /// The requested operation requires a started ring.
    NotStarted,
}

/// Per-channel state shared between a [`AnyDmaChannel`] and its IRQ handler.
///
/// One `static` per channel singleton is created by `impl_dma_channel` and
/// reached through the instance type, so callers never supply or name it.
pub struct DmaState {
    active: critical_section::Mutex<Cell<Option<ActiveChannel>>>,
    ch: AtomicPtr<()>,
    layout: AtomicU8,
    mode: AtomicU8,
    half_irqs: AtomicUsize,
    completion_irqs: AtomicU32,
    error_status: AtomicU32,
    waker: AtomicWaker,
}

impl DmaState {
    /// Create empty state suitable for a `static`.
    pub(crate) const fn new() -> Self {
        Self {
            active: critical_section::Mutex::new(Cell::new(None)),
            ch: AtomicPtr::new(core::ptr::null_mut()),
            layout: AtomicU8::new(LAYOUT_DMA3),
            mode: AtomicU8::new(MODE_IDLE),
            half_irqs: AtomicUsize::new(0),
            completion_irqs: AtomicU32::new(0),
            error_status: AtomicU32::new(0),
            waker: AtomicWaker::new(),
        }
    }

    fn channel(&self) -> Option<RawChannel> {
        let ptr = self.ch.load(Ordering::Acquire);
        (!ptr.is_null()).then(|| RawChannel {
            ptr: ptr.cast(),
            layout: self.layout.load(Ordering::Relaxed),
        })
    }

    fn on_interrupt(&self) {
        let mode = self.mode.load(Ordering::Acquire);
        let Some(ch) = self.channel().filter(|_| mode != MODE_IDLE) else {
            return;
        };
        if ch.read32(0x08) & CH_INT_INT != 0 {
            ch.write32(0x08, CH_INT_INT);
            self.completion_irqs.fetch_add(1, Ordering::Relaxed);
            if mode == MODE_CIRCULAR {
                self.half_irqs.fetch_add(1, Ordering::AcqRel);
            }
            self.waker.wake();
        }
    }

    fn on_error(&self) {
        let Some(ch) = self.channel() else { return };
        if ch.read32(0x00) & CH_CSR_EEI == 0 {
            return;
        }
        let es = ch.read32(0x04);
        if es & CH_ES_ERR != 0 {
            self.error_status.store(es, Ordering::Release);
            ch.write32(0x04, CH_ES_ERR);
            self.waker.wake();
        }
    }

    unsafe fn attach(&'static self, controller: usize, completion: Line, error: Option<Line>) {
        critical_section::with(|cs| {
            for line in self
                .track(cs, controller, completion, error)
                .into_iter()
                .flatten()
            {
                // SAFETY: attach requires a binding for each source.
                unsafe { crate::interrupt::enable_line(line) };
            }
        });
    }

    fn track(
        &'static self,
        cs: critical_section::CriticalSection<'_>,
        controller: usize,
        completion: Line,
        error: Option<Line>,
    ) -> [Option<Line>; 2] {
        let head = ACTIVE.borrow(cs);
        let enable = unused_lines(cs, completion, error);
        self.active.borrow(cs).set(Some(ActiveChannel {
            controller,
            completion,
            error,
            next: head.get(),
        }));
        head.set(Some(self));
        enable
    }

    fn detach(&'static self) {
        critical_section::with(|cs| {
            for line in self.untrack(cs).into_iter().flatten() {
                crate::interrupt::disable_line(line);
            }
        });
    }

    fn untrack(&'static self, cs: critical_section::CriticalSection<'_>) -> [Option<Line>; 2] {
        let Some(active) = self.active.borrow(cs).take() else {
            return [None; 2];
        };
        let head = ACTIVE.borrow(cs);
        if head.get().is_some_and(|state| core::ptr::eq(state, self)) {
            head.set(active.next);
        } else {
            let (previous, mut channel) = consortium_core::log::unwrap!(
                channels(cs).find(|(_, channel)| channel
                    .next
                    .is_some_and(|state| core::ptr::eq(state, self))),
                "registered DMA channel"
            );
            channel.next = active.next;
            previous.active.borrow(cs).set(Some(channel));
        }
        unused_lines(cs, active.completion, active.error)
    }
}

fn unused_lines(
    cs: critical_section::CriticalSection<'_>,
    completion: Line,
    error: Option<Line>,
) -> [Option<Line>; 2] {
    [Some(completion), error]
        .map(|line| line.filter(|&line| !channels(cs).any(|(_, channel)| channel.uses(line))))
}

// Only claimed async channels are listed. A controller handler therefore reads MMIO
// only for channels this core owns, even when channel pages are protected by TRDC.
static ACTIVE: critical_section::Mutex<Cell<Option<&'static DmaState>>> =
    critical_section::Mutex::new(Cell::new(None));

#[derive(Clone, Copy)]
struct ActiveChannel {
    controller: usize,
    completion: Line,
    error: Option<Line>,
    next: Option<&'static DmaState>,
}

impl ActiveChannel {
    fn uses(self, line: Line) -> bool {
        self.completion == line || self.error == Some(line)
    }
}

fn channels(
    cs: critical_section::CriticalSection<'_>,
) -> impl Iterator<Item = (&'static DmaState, ActiveChannel)> + '_ {
    let entry = move |state: &'static DmaState| Some((state, state.active.borrow(cs).get()?));
    core::iter::successors(
        ACTIVE.borrow(cs).get().and_then(entry),
        move |(_, channel)| channel.next.and_then(entry),
    )
}

/// Shared error handler for the eDMA controller at management-page address `BASE`.
///
/// Refer to it as `<Channel as Instance>::ErrorHandler` in a binding. Install
/// it once per controller, alongside any other handlers sharing its CPU vector.
pub struct ErrorInterruptHandler<const BASE: usize>;

// Async construction requires this handler bound to the generated
// controller error signal. The handler only visits active channels of BASE.
impl<I: Interrupt, const BASE: usize> Handler<I> for ErrorInterruptHandler<BASE> {
    unsafe fn on_interrupt() {
        critical_section::with(|cs| {
            for (state, channel) in channels(cs) {
                if channel.controller == BASE && channel.error.is_some() {
                    state.on_error();
                }
            }
        });
    }
}

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig;

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance: crate::claim::Clocked {
    /// Management-page base of the controller this channel belongs to.
    fn management() -> *mut ();
    /// This channel's dedicated interrupt state.
    fn state() -> &'static DmaState;
}

::consortium_hal::lines! {
    /// Interrupt lines of an eDMA channel.
    pub struct Lines {
        /// The channel's completion line. eDMA4/eDMA5 channels share it with
        /// the other channel of their pair (`n_n+1`); on i.MX 95/952 eDMA5
        /// controllers past the first it is an IRQSTEER input.
        ch,
        /// The controller's error line, shared by all of its channels.
        error,
    }
}

/// One eDMA channel the [`AnyDmaChannel`] driver can claim.
///
/// Implemented by the generated `<CONTROLLER>_CH<n>` singletons; sealed so the
/// controller base, class, and channel index stay single-sourced from the chip
/// database.
#[allow(private_bounds)]
pub trait Instance: SealedInstance + consortium_hal::Instance<Hw = HwConfig> {
    /// Shared error handler for the controller this channel belongs to.
    type ErrorHandler;

    /// Controller class, which selects the TCD layout and mux scheme.
    const CONTROLLER: DmaController;
    /// Zero-based channel index within the controller.
    const CHANNEL: usize;
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
}

/// Bind a generated channel singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_dma_channel {
    ($instance:ident, $management:expr, $controller:ident, $channel:expr, $lines:tt) => {
        ::consortium_hal::impl_signals!(crate, dma, $instance, $lines);

        crate::claim::clocked!($instance);

        impl crate::dma::SealedInstance for crate::peripherals::$instance {

            #[inline]
            fn management() -> *mut () {
                $management as *mut ()
            }

            #[inline]
            fn state() -> &'static crate::dma::DmaState {
                static STATE: crate::dma::DmaState = crate::dma::DmaState::new();
                &STATE
            }
        }

        impl ::consortium_hal::Instance for crate::peripherals::$instance {
            type Hw = crate::dma::HwConfig;
        }

        impl crate::dma::Instance for crate::peripherals::$instance {
            type ErrorHandler = crate::dma::ErrorInterruptHandler<{ $management }>;
            const CONTROLLER: crate::dma::DmaController = crate::dma::DmaController::$controller;
            const CHANNEL: usize = $channel;
            const LINES: crate::dma::Lines = ::consortium_hal::lines_value!(crate::dma::Lines $lines);
        }

        crate::dma::impl_dma_channel!(@routing $controller, $instance);
    };
    // eDMA3 routes request `n` to channel `n` only, so its channels carry no
    // routing marker: the generated request impls name the one channel instead.
    (@routing Dma3, $instance:ident) => {};
    (@routing Dma4, $instance:ident) => {
        impl crate::dma::Dma4Channel for crate::peripherals::$instance {}
    };
    (@routing Dma5, $instance:ident) => {
        impl crate::dma::Dma5Channel for crate::peripherals::$instance {}
    };
}
pub(crate) use impl_dma_channel;

/// An eDMA4 channel, which can serve any eDMA4 request through its mux.
///
/// The bound of the generated request impls for eDMA4 requests.
pub trait Dma4Channel: Instance {}

/// An eDMA5 channel, which can serve any eDMA5 request through its mux.
///
/// The bound of the generated request impls for eDMA5 requests.
pub trait Dma5Channel: Instance {}

/// Declare a request trait in a driver module.
///
/// The trait is implemented by the channel singletons that can serve the
/// request, never by hand: [`dma_trait_impl`] invocations in the generated
/// `peripherals` module are its only impls. `$extra` adds a marker parameter,
/// such as a timer channel.
macro_rules! dma_trait {
    ($(#[$attr:meta])* $name:ident $(, $extra:ident: $bound:path)?) => {
        $(#[$attr])*
        ///
        /// Implemented by the channel singletons that can serve this request
        /// (see [`crate::dma`]); the impls are generated from the chip's
        /// signal database.
        #[diagnostic::on_unimplemented(
            message = "DMA channel `{Self}` cannot serve this request of `{T}`",
            label = "this channel cannot carry the request",
            note = "eDMA3 routes request n only to `DMA3_CH<n>`; eDMA4 and eDMA5 channels take any request of their controller",
            note = "if no channel is listed below, `{T}` has no such DMA request on this chip"
        )]
        pub trait $name<T $(, $extra: $bound)?>: crate::dma::Instance {
            /// The request line, with the controller that routes it.
            const REQUEST: crate::dma::DmaRequest;
        }
    };
}
pub(crate) use dma_trait;

/// Implement a request trait for the channels that can serve the request.
/// Invoked only by the generated `peripherals` module.
///
/// eDMA4/eDMA5 requests are implemented for every channel of the controller;
/// an eDMA3 request `n` only for `DMA3_CH<n>`, which the generator names.
macro_rules! dma_trait_impl {
    ($module:ident :: $trait:ident, $peri:ident $([$extra:path])?, Dma3, $channel:ident, $request:expr) => {
        impl crate::$module::$trait<crate::peripherals::$peri $(, $extra)?>
            for crate::peripherals::$channel
        {
            const REQUEST: crate::dma::DmaRequest =
                crate::dma::DmaRequest::new(crate::dma::DmaController::Dma3, $request);
        }
    };
    ($module:ident :: $trait:ident, $peri:ident $([$extra:path])?, Dma4, $request:expr) => {
        impl<C: crate::dma::Dma4Channel> crate::$module::$trait<crate::peripherals::$peri $(, $extra)?>
            for C
        {
            const REQUEST: crate::dma::DmaRequest =
                crate::dma::DmaRequest::new(crate::dma::DmaController::Dma4, $request);
        }
    };
    ($module:ident :: $trait:ident, $peri:ident $([$extra:path])?, Dma5, $request:expr) => {
        impl<C: crate::dma::Dma5Channel> crate::$module::$trait<crate::peripherals::$peri $(, $extra)?>
            for C
        {
            const REQUEST: crate::dma::DmaRequest =
                crate::dma::DmaRequest::new(crate::dma::DmaController::Dma5, $request);
        }
    };
}
pub(crate) use dma_trait_impl;

/// Exclusive handle to one eDMA channel that remembers which singleton it is.
///
/// Drivers take `&mut DmaChannel<'_, D, Async>` with a request bound on `D`, such as
/// `D: uart::TxDma<T>`, so passing a channel that cannot serve the request
/// fails to compile. Every [`AnyDmaChannel`] method is reachable through
/// `Deref`, including the raw `unsafe` peripheral transfers.
pub struct DmaChannel<'d, D, M> {
    inner: AnyDmaChannel<'d, M>,
    _channel: PhantomData<D>,
}

impl<'d, D: Instance> DmaChannel<'d, D, Blocking> {
    /// Claim a channel for polling transfers.
    ///
    /// A polling transfer has no `Future` implementation.
    ///
    /// ```compile_fail,E0277
    /// use consortium_hal_imx9::dma::DmaChannel;
    /// use consortium_hal_imx9::{Assigned, peripherals::DMA3_CH0};
    ///
    /// async fn copy(peri: Assigned<'_, DMA3_CH0>, src: &[u8], dst: &mut [u8]) {
    ///     let mut channel = DmaChannel::new_blocking(peri).unwrap();
    ///     channel.mem_to_mem(src, dst).await.unwrap();
    /// }
    /// ```
    pub fn new_blocking(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, D>>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        D: 'd,
    {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_blocking_raw(peri, hw) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_blocking_raw(
        peri: Peri<'d, D>,
        _hw: HwConfig,
    ) -> Result<Self, crate::claim::ClaimError> {
        // SAFETY: The caller supplies the configuration for this DMA channel.
        unsafe { AnyDmaChannel::new_blocking_raw(peri, _hw) }.map(Self::from_inner)
    }
}

impl<'d, D: Instance + InterruptSignal<signal::ch>> DmaChannel<'d, D, Async> {
    /// Claim a channel for interrupt-driven transfers, with controller error delivery.
    pub fn new<E>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, D>>,
        irqs: impl Binding<<D as InterruptSignal<signal::ch>>::Interrupt, InterruptHandler<D>>
        + Binding<E, D::ErrorHandler>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        E: Interrupt,
        D: InterruptSignal<signal::error, Interrupt = E>,
        D::ErrorHandler: Handler<E>,
        D: 'd,
    {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_raw(peri, hw, irqs) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_raw<E>(
        peri: Peri<'d, D>,
        _hw: HwConfig,
        irqs: impl Binding<<D as InterruptSignal<signal::ch>>::Interrupt, InterruptHandler<D>>
        + Binding<E, D::ErrorHandler>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        E: Interrupt,
        D: InterruptSignal<signal::error, Interrupt = E>,
        D::ErrorHandler: Handler<E>,
    {
        // SAFETY: The caller supplies the configuration for this DMA channel.
        unsafe { AnyDmaChannel::new_raw(peri, _hw, irqs) }.map(Self::from_inner)
    }

    /// Claim a channel whose completion is interrupt-driven and whose errors
    /// are polled cooperatively. Use this when the core has no controller
    /// error line, as for EDMA5_3 on i.MX 95.
    ///
    /// With no error line, a pending transfer's future re-wakes itself on
    /// every poll so it can check the error status, so the executor never
    /// sleeps while one is outstanding. Prefer [`Self::new`] wherever the
    /// controller has an error line.
    pub fn new_with_polled_errors(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, D>>,
        irqs: impl Binding<D::Interrupt, InterruptHandler<D>>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        D: 'd,
    {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_with_polled_errors_raw(peri, hw, irqs) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_with_polled_errors_raw(
        peri: Peri<'d, D>,
        _hw: HwConfig,
        irqs: impl Binding<D::Interrupt, InterruptHandler<D>>,
    ) -> Result<Self, crate::claim::ClaimError> {
        // SAFETY: The caller supplies the configuration for this DMA channel.
        unsafe { AnyDmaChannel::new_with_polled_errors_raw(peri, _hw, irqs) }.map(Self::from_inner)
    }
}

impl<'d, D, M> DmaChannel<'d, D, M> {
    fn from_inner(inner: AnyDmaChannel<'d, M>) -> Self {
        Self {
            inner,
            _channel: PhantomData,
        }
    }

    /// Wrap an untyped channel for fake-register tests.
    #[cfg(test)]
    pub(crate) fn assume(inner: AnyDmaChannel<'d, M>) -> Self {
        Self::from_inner(inner)
    }

    /// Forget which singleton this channel is.
    pub fn degrade(self) -> AnyDmaChannel<'d, M> {
        self.inner
    }
}

impl<'d, D, M> core::ops::Deref for DmaChannel<'d, D, M> {
    type Target = AnyDmaChannel<'d, M>;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl<D, M> core::ops::DerefMut for DmaChannel<'_, D, M> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

/// Interrupt handler for the channel's completion line.
pub struct InterruptHandler<T>(PhantomData<T>);

// Only the line generated for this channel can bind the handler.
impl<T: Instance + InterruptSignal<signal::ch>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() {
        T::state().on_interrupt();
    }
}

/// Exclusive handle to a DMA channel with its singleton type erased.
pub struct AnyDmaChannel<'d, M> {
    _claim: crate::claim::Claim,
    channel: ChannelRegisters,
    _lifetime: PhantomData<(&'d mut (), M)>,
}

struct ChannelRegisters {
    ch: RawChannel,
    channel: usize,
    controller: DmaController,
    mux: Option<*mut u32>,
    interrupts: bool,
    error_irq: bool,
    options: TransferOptions,
    state: &'static DmaState,
}

#[derive(Clone, Copy)]
struct RawChannel {
    ptr: *mut u8,
    layout: u8,
}

// SAFETY: the channel page denotes hardware state, not Rust-owned memory.
// Exclusive mutation is enforced by the unsafe `AnyDmaChannel` constructors.
unsafe impl Send for RawChannel {}
// SAFETY: IRQ and thread contexts may access disjoint/status registers through
// volatile operations; higher-level ownership serializes transfer setup.
unsafe impl Sync for RawChannel {}

impl RawChannel {
    /// Wait for the channel to finish its current minor loop after `ERQ` was
    /// cleared. Bounded: a channel stuck active (its bus master stalled) is
    /// torn down by the caller anyway, which is all a halt can do.
    fn wait_inactive(self) {
        let _ = Timeout::DEFAULT.spin(|| (self.read32(0x00) & CH_CSR_ACTIVE == 0).then_some(()));
    }

    fn read32(self, offset: usize) -> u32 {
        // SAFETY: constructors validate the controller layout and the caller
        // guarantees that its register block remains mapped.
        // SAFETY: `offset` is within the selected channel-page layout.
        let register = unsafe { self.ptr.add(offset) }.cast::<u32>();
        // SAFETY: the register is mapped, aligned, and readable.
        unsafe { register.read_volatile() }
    }

    fn write32(self, offset: usize, value: u32) {
        // SAFETY: same register-block invariant as `read32`.
        // SAFETY: `offset` is within the selected channel-page layout.
        let register = unsafe { self.ptr.add(offset) }.cast::<u32>();
        // SAFETY: the register is mapped, aligned, and writable.
        unsafe { register.write_volatile(value) }
    }

    fn read16(self, offset: usize) -> u16 {
        // SAFETY: same register-block invariant as `read32`; all supplied
        // offsets are halfword aligned.
        // SAFETY: `offset` is within the selected channel-page layout.
        let register = unsafe { self.ptr.add(offset) }.cast::<u16>();
        // SAFETY: the register is mapped, aligned, and readable.
        unsafe { register.read_volatile() }
    }

    fn write16(self, offset: usize, value: u16) {
        // SAFETY: same register-block invariant as `read16`.
        // SAFETY: `offset` is within the selected channel-page layout.
        let register = unsafe { self.ptr.add(offset) }.cast::<u16>();
        // SAFETY: the register is mapped, aligned, and writable.
        unsafe { register.write_volatile(value) }
    }

    const fn soff_offset(self) -> usize {
        if self.layout == LAYOUT_DMA5 {
            0x28
        } else {
            0x24
        }
    }

    const fn attr_offset(self) -> usize {
        if self.layout == LAYOUT_DMA5 {
            0x2a
        } else {
            0x26
        }
    }

    const fn nbytes_offset(self) -> usize {
        if self.layout == LAYOUT_DMA5 {
            0x2c
        } else {
            0x28
        }
    }

    const fn slast_offset(self) -> usize {
        if self.layout == LAYOUT_DMA5 {
            0x30
        } else {
            0x2c
        }
    }

    const fn daddr_offset(self) -> usize {
        if self.layout == LAYOUT_DMA5 {
            0x38
        } else {
            0x30
        }
    }

    const fn doff_offset(self) -> usize {
        if self.layout == LAYOUT_DMA5 {
            0x48
        } else {
            0x34
        }
    }

    const fn citer_offset(self) -> usize {
        if self.layout == LAYOUT_DMA5 {
            0x4a
        } else {
            0x36
        }
    }

    const fn dlast_offset(self) -> usize {
        if self.layout == LAYOUT_DMA5 {
            0x40
        } else {
            0x38
        }
    }

    const fn tcd_csr_offset(self) -> usize {
        if self.layout == LAYOUT_DMA5 {
            0x4c
        } else {
            0x3c
        }
    }

    const fn biter_offset(self) -> usize {
        if self.layout == LAYOUT_DMA5 {
            0x4e
        } else {
            0x3e
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
struct Tcd {
    src: u32,
    soff: u16,
    attr: u16,
    slast: u32,
    dst: u32,
    doff: u16,
    dlast: u32,
    nbytes: u32,
    major_count: u16,
    csr: u16,
    erq: bool,
}

/// Caller-provided eDMA scatter-gather storage.
///
/// Its hardware image is first and aligned for either controller format:
/// 32-byte TCDs on eDMA3/4 and 64-byte-aligned TCDs on eDMA5.
#[repr(C, align(64))]
#[derive(Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DmaNode {
    words: [u32; 16],
    tcd: Tcd,
}

impl DmaNode {
    /// Create an empty node suitable for static initialization.
    pub const fn new() -> Self {
        Self {
            words: [0; 16],
            tcd: Tcd {
                src: 0,
                soff: 0,
                attr: 0,
                slast: 0,
                dst: 0,
                doff: 0,
                dlast: 0,
                nbytes: 0,
                major_count: 0,
                csr: 0,
                erq: false,
            },
        }
    }

    fn encode(&mut self, layout: u8, tcd: Tcd) {
        let source = u32::from(tcd.soff) | (u32::from(tcd.attr) << 16);
        let destination = u32::from(tcd.doff) | (u32::from(tcd.major_count) << 16);
        let control = u32::from(tcd.csr) | (u32::from(tcd.major_count) << 16);
        self.words = if layout == LAYOUT_DMA5 {
            [
                tcd.src,
                0,
                source,
                tcd.nbytes,
                tcd.slast,
                0,
                tcd.dst,
                0,
                tcd.dlast,
                0,
                destination,
                control,
                0,
                0,
                0,
                0,
            ]
        } else {
            [
                tcd.src,
                source,
                tcd.nbytes,
                tcd.slast,
                tcd.dst,
                destination,
                tcd.dlast,
                control,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ]
        }
        .map(u32::to_le);
    }
}

impl Default for DmaNode {
    fn default() -> Self {
        Self::new()
    }
}

/// A scatter-gather list could not be built or started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ScatterGatherError {
    /// The descriptor storage is full.
    Full,
    /// The list has no transfers.
    Empty,
    /// The segment length is zero, mismatched, or exceeds the controller limit.
    InvalidLength,
    /// A hardware request needs exactly one fixed peripheral address.
    InvalidDirection,
    /// The nodes do not meet the alignment of the hardware TCD format.
    NodePlacement,
    /// The request belongs to a different controller or fixed eDMA3 channel.
    WrongController,
}

/// Build a finite chain of eDMA transfer descriptors.
pub struct ScatterGatherBuilder<'a> {
    nodes: &'static mut [DmaNode],
    len: usize,
    request: Option<DmaRequest>,
    _buffers: PhantomData<&'a mut [u8]>,
}

impl<'a> ScatterGatherBuilder<'a> {
    /// Build a software-requested list of memory transfers.
    pub fn new(nodes: &'static mut [DmaNode]) -> Self {
        Self {
            nodes,
            len: 0,
            request: None,
            _buffers: PhantomData,
        }
    }

    /// Build a list paced by a peripheral request. Use [`Self::push_raw`] to
    /// specify the fixed peripheral register in each segment.
    pub fn new_with_request(nodes: &'static mut [DmaNode], request: DmaRequest) -> Self {
        Self {
            request: Some(request),
            ..Self::new(nodes)
        }
    }

    /// Append an equal-length source and destination to a software list.
    pub fn push<W: DmaWord>(
        &mut self,
        src: &'a [W],
        dst: &'a mut [W],
    ) -> Result<(), ScatterGatherError> {
        if src.len() != dst.len() {
            return Err(ScatterGatherError::InvalidLength);
        }
        // SAFETY: the slices cover the whole transfer with exclusive destination access.
        unsafe { self.push_raw(src.as_ptr(), dst.as_mut_ptr(), src.len(), true, true) }
    }

    /// Append a segment with explicit address increments.
    ///
    /// # Safety
    /// Each pointer must remain valid for its DMA access for `'a`. The source
    /// and destination must not overlap. A fixed peripheral address must match
    /// the selected request, transfer width and direction.
    pub unsafe fn push_raw<W: DmaWord>(
        &mut self,
        src: *const W,
        dst: *mut W,
        len: usize,
        increment_source: bool,
        increment_destination: bool,
    ) -> Result<(), ScatterGatherError> {
        let word = size_of_word::<W>();
        let (nbytes, major_count) = if self.request.is_some() {
            if increment_source == increment_destination {
                return Err(ScatterGatherError::InvalidDirection);
            }
            if !(1..=MAX_PERIPHERAL_TRANSFER).contains(&len) {
                return Err(ScatterGatherError::InvalidLength);
            }
            (u32::from(word), len as u16)
        } else {
            let bytes = len
                .checked_mul(usize::from(word))
                .filter(|bytes| (1..=MAX_MEM_TRANSFER).contains(bytes))
                .ok_or(ScatterGatherError::InvalidLength)?;
            (bytes as u32, 1)
        };
        let node = self
            .nodes
            .get_mut(self.len)
            .ok_or(ScatterGatherError::Full)?;
        node.tcd = Tcd {
            src: address(src),
            soff: if increment_source { word } else { 0 },
            attr: attributes::<W>(),
            slast: 0,
            dst: address(dst),
            doff: if increment_destination { word } else { 0 },
            dlast: 0,
            nbytes,
            major_count,
            csr: 0,
            erq: false,
        };
        self.len += 1;
        Ok(())
    }

    /// Start the list. The transfer completes after the last node.
    ///
    /// # Safety
    /// Place descriptors and buffers in DMA-coherent RAM visible to the
    /// controller. The platform must grant access to the request's mux when
    /// the controller has one. Keep the transfer guard alive until completion
    /// or drop it before accessing its
    /// buffers. Dropping a software-requested chain waits for it to finish.
    pub unsafe fn start<'run, M>(
        &'run mut self,
        channel: &'run mut AnyDmaChannel<'_, M>,
    ) -> Result<Transfer<'run, M>, ScatterGatherError> {
        let regs = &mut channel.channel;
        let nodes = &mut self.nodes[..self.len];
        let base = nodes.as_ptr() as usize;
        let software = self.request.is_none();
        regs.setup_list(nodes, base, self.request)?;
        Ok(Transfer {
            channel: regs,
            chain: Some(if software {
                ChainStart::Software
            } else {
                ChainStart::Peripheral
            }),
            _mode: PhantomData,
        })
    }
}

impl<'d> AnyDmaChannel<'d, Blocking> {
    /// Claim a channel for polling without installing an interrupt binding.
    pub fn new_blocking<T: Instance + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
    ) -> Result<Self, crate::claim::ClaimError> {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_blocking_raw(peri, hw) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_blocking_raw<T: Instance>(
        peri: Peri<'d, T>,
        _hw: HwConfig,
    ) -> Result<Self, crate::claim::ClaimError> {
        Self::new_inner(peri)
    }
}

impl<'d> AnyDmaChannel<'d, Async> {
    /// Claim a channel with bindings for completion and controller errors.
    pub fn new<T, E>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<<T as InterruptSignal<signal::ch>>::Interrupt, InterruptHandler<T>>
        + Binding<E, T::ErrorHandler>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        T: Instance + InterruptSignal<signal::ch> + InterruptSignal<signal::error, Interrupt = E>,
        E: Interrupt,
        T::ErrorHandler: Handler<E>,
        T: 'd,
    {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_raw(peri, hw, irqs) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_raw<T, E>(
        peri: Peri<'d, T>,
        _hw: HwConfig,
        _irqs: impl Binding<<T as InterruptSignal<signal::ch>>::Interrupt, InterruptHandler<T>>
        + Binding<E, T::ErrorHandler>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        T: Instance + InterruptSignal<signal::ch> + InterruptSignal<signal::error, Interrupt = E>,
        E: Interrupt,
        T::ErrorHandler: Handler<E>,
    {
        Self::new_async(peri, T::LINES.error)
    }

    /// Claim a channel with a completion binding and poll its errors.
    ///
    /// With no error line, a pending transfer's future re-wakes itself on
    /// every poll so it can check the error status, so the executor never
    /// sleeps while one is outstanding. Prefer [`Self::new`] wherever the
    /// controller has an error line.
    pub fn new_with_polled_errors<T: Instance + InterruptSignal<signal::ch> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
    ) -> Result<Self, crate::claim::ClaimError> {
        let peri = peri.into_assigned();
        let (peri, hw) = peri.into_parts();
        // SAFETY: Assigned proves this singleton's platform configuration.
        unsafe { Self::new_with_polled_errors_raw(peri, hw, irqs) }
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_with_polled_errors_raw<T: Instance + InterruptSignal<signal::ch>>(
        peri: Peri<'d, T>,
        _hw: HwConfig,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
    ) -> Result<Self, crate::claim::ClaimError> {
        Self::new_async(peri, None)
    }

    fn new_async<T: Instance + InterruptSignal<signal::ch>>(
        peri: Peri<'d, T>,
        error: Option<Line>,
    ) -> Result<Self, crate::claim::ClaimError> {
        let mut driver = Self::new_inner(peri)?;
        driver.channel.interrupts = true;
        driver.channel.error_irq = error.is_some();
        driver.channel.publish();
        // SAFETY: the caller proved the completion binding and, if present,
        // the controller error binding. The channel is still halted.
        unsafe {
            driver
                .channel
                .state
                .attach(T::management() as usize, T::LINE, error)
        };
        Ok(driver)
    }

    #[cfg(test)]
    pub(crate) fn claim(
        controller: DmaController,
        base: *mut (),
        channel: usize,
        state: &'static DmaState,
    ) -> Self {
        let mut channel = ChannelRegisters::claim(controller, base, channel, state);
        channel.interrupts = true;
        channel.error_irq = true;
        channel.publish();
        Self {
            _claim: crate::claim::Claim::unclaimed(),
            channel,
            _lifetime: PhantomData,
        }
    }
}

impl<'d, M> AnyDmaChannel<'d, M> {
    /// Completion interrupts acknowledged by this channel's handler.
    pub fn completion_interrupts(&self) -> u32 {
        self.channel.state.completion_irqs.load(Ordering::Relaxed)
    }

    fn new_inner<T: Instance>(_peri: Peri<'d, T>) -> Result<Self, crate::claim::ClaimError> {
        // Linux may have closed the gate of an unclaimed peripheral on i.MX 93.
        let claim = crate::claim::enable::<T>()?;
        let channel =
            ChannelRegisters::claim(T::CONTROLLER, T::management(), T::CHANNEL, T::state());
        channel.halt();
        channel.state.detach();
        channel.state.completion_irqs.store(0, Ordering::Relaxed);
        channel
            .state
            .ch
            .store(core::ptr::null_mut(), Ordering::Release);
        Ok(Self {
            _claim: claim,
            channel,
            _lifetime: PhantomData,
        })
    }
}

impl ChannelRegisters {
    /// Derive the channel page, TCD layout, and request mux from the
    /// controller's management page.
    ///
    fn claim(
        controller: DmaController,
        base: *mut (),
        channel: usize,
        state: &'static DmaState,
    ) -> Self {
        let (layout, count, stride) = match controller {
            DmaController::Dma3 => (LAYOUT_DMA3, 31, 0x1_0000),
            // PERI_DMA4.h says 0x1000, but the bus faults there. Linux (imx93_data4)
            // and the MCUX driver (EDMA_CHANNEL_ARRAY_STEP) use 0x8000.
            DmaController::Dma4 => (LAYOUT_DMA4, 64, 0x8000),
            DmaController::Dma5 => (LAYOUT_DMA5, 64, 0x8000),
        };
        assert!(channel < count, "eDMA channel index out of range");
        let management = base.cast::<u8>();
        let ch = RawChannel {
            ptr: management.wrapping_add(0x1_0000 + channel * stride),
            layout,
        };
        let mux = match controller {
            DmaController::Dma3 => None,
            DmaController::Dma4 => Some(ch.ptr.wrapping_add(0x14).cast()),
            DmaController::Dma5 => Some(management.wrapping_add(0x200 + channel * 4).cast()),
        };
        Self {
            ch,
            channel,
            controller,
            mux,
            interrupts: false,
            error_irq: false,
            options: TransferOptions::default(),
            state,
        }
    }

    fn publish(&self) {
        self.state.layout.store(self.ch.layout, Ordering::Relaxed);
        self.state.ch.store(self.ch.ptr.cast(), Ordering::Release);
    }

    fn request_matches(&self, request: DmaRequest) -> bool {
        self.controller == request.controller
            && (self.controller != DmaController::Dma3
                || self.channel == usize::from(request.source))
    }

    fn check_request(&self, request: DmaRequest) {
        assert_eq!(
            self.controller, request.controller,
            "DMA request is routed through a different eDMA controller"
        );
        if self.controller == DmaController::Dma3 {
            assert_eq!(
                self.channel, request.source as usize,
                "eDMA3 has fixed request-to-channel routing"
            );
        } else if let Some(mux) = self.mux {
            // SAFETY: `new_on` derived the controller-specific mux register
            // from the caller-validated management page.
            unsafe { mux.write_volatile(u32::from(request.source)) };
        }
    }

    fn setup_list(
        &mut self,
        nodes: &mut [DmaNode],
        base: usize,
        request: Option<DmaRequest>,
    ) -> Result<(), ScatterGatherError> {
        if nodes.is_empty() {
            return Err(ScatterGatherError::Empty);
        }
        let layout = self.ch.layout;
        let alignment = if layout == LAYOUT_DMA5 { 64 } else { 32 };
        if !base.is_multiple_of(alignment) {
            return Err(ScatterGatherError::NodePlacement);
        }
        if let Some(request) = request {
            if !self.request_matches(request) {
                return Err(ScatterGatherError::WrongController);
            }
            self.check_request(request);
        }
        let software = request.is_none();
        let stride = core::mem::size_of::<DmaNode>();
        let mut head = nodes[0].tcd;
        let len = nodes.len();
        for (index, node) in nodes.iter_mut().enumerate() {
            let mut tcd = node.tcd;
            let last = index + 1 == len;
            if last {
                if self.interrupts {
                    tcd.csr |= TCD_CSR_INTMAJOR;
                }
                if !software {
                    tcd.csr |= TCD_CSR_DREQ;
                }
            } else {
                tcd.csr |= TCD_CSR_ESG;
                tcd.dlast = (base + (index + 1) * stride) as u32;
            }
            if software {
                tcd.csr |= TCD_CSR_START;
            }
            if index == 0 {
                tcd.erq = !software;
                head = tcd;
            }
            node.encode(layout, tcd);
        }
        self.setup(head, MODE_ONESHOT);
        Ok(())
    }

    fn setup(&mut self, tcd: Tcd, mode: u8) {
        self.halt();
        let ch = self.ch;
        if let Some(priority) = self.options.priority {
            // CH_PRI.APL is independent of the arbitration group and
            // preemption settings, which remain platform-owned.
            ch.write32(0x10, (ch.read32(0x10) & !7) | priority as u32);
        }
        ch.write32(0x04, CH_ES_ERR);
        ch.write32(0x08, CH_INT_INT);
        self.state.half_irqs.store(0, Ordering::Release);
        self.state.error_status.store(0, Ordering::Release);
        ch.write32(0x20, tcd.src);
        if ch.layout == LAYOUT_DMA5 {
            ch.write32(0x24, 0);
        }
        ch.write16(ch.soff_offset(), tcd.soff);
        ch.write16(ch.attr_offset(), tcd.attr);
        ch.write32(ch.nbytes_offset(), tcd.nbytes);
        ch.write32(ch.slast_offset(), tcd.slast);
        if ch.layout == LAYOUT_DMA5 {
            ch.write32(0x34, if tcd.slast == 0 { 0 } else { u32::MAX });
        }
        ch.write32(ch.daddr_offset(), tcd.dst);
        if ch.layout == LAYOUT_DMA5 {
            ch.write32(0x3c, 0);
        }
        ch.write16(ch.doff_offset(), tcd.doff);
        ch.write16(ch.citer_offset(), tcd.major_count);
        ch.write32(ch.dlast_offset(), tcd.dlast);
        if ch.layout == LAYOUT_DMA5 {
            ch.write32(
                0x44,
                if tcd.dlast == 0 || tcd.csr & TCD_CSR_ESG != 0 {
                    0
                } else {
                    u32::MAX
                },
            );
        }
        ch.write16(ch.biter_offset(), tcd.major_count);
        self.state.mode.store(mode, Ordering::Release);
        fence(Ordering::SeqCst);
        ch.write32(0x00, self.error_enable());
        let irq_mask = TCD_CSR_INTMAJOR | TCD_CSR_INTHALF;
        ch.write16(
            ch.tcd_csr_offset(),
            if self.interrupts {
                tcd.csr
            } else {
                tcd.csr & !irq_mask
            },
        );
        if tcd.erq {
            ch.write32(0x00, self.error_enable() | CH_CSR_ERQ);
        }
    }
}

impl<M> AnyDmaChannel<'_, M> {
    /// Apply options to subsequently started transfers on this channel.
    pub fn set_transfer_options(&mut self, options: TransferOptions) {
        self.channel.options = options;
    }

    /// Controller class of this channel.
    pub const fn controller(&self) -> DmaController {
        self.channel.controller
    }

    /// Copy one equal-length typed block.
    pub fn mem_to_mem<'a, W: DmaWord>(
        &'a mut self,
        src: &'a [W],
        dst: &'a mut [W],
    ) -> Transfer<'a, M> {
        assert!(!src.is_empty() && src.len() == dst.len());
        let bytes = byte_len::<W>(src.len(), MAX_MEM_TRANSFER);
        self.channel.setup(
            Tcd {
                src: address(src.as_ptr()),
                soff: size_of_word::<W>(),
                attr: attributes::<W>(),
                slast: 0,
                dst: address(dst.as_mut_ptr()),
                doff: size_of_word::<W>(),
                dlast: 0,
                nbytes: bytes as u32,
                major_count: 1,
                csr: TCD_CSR_INTMAJOR | TCD_CSR_START,
                erq: false,
            },
            MODE_ONESHOT,
        );
        Transfer::new(&mut self.channel)
    }

    /// Write a finite typed block to a peripheral register.
    ///
    /// # Safety
    ///
    /// `dst` must be the data register corresponding to `request`, and the
    /// platform must route that request to this channel.
    pub unsafe fn write_peripheral<'a, W: DmaWord>(
        &'a mut self,
        src: &'a [W],
        dst: *mut W,
    ) -> Transfer<'a, M> {
        // SAFETY: the caller owns request routing and validates the register.
        unsafe { self.write_peripheral_inner(src, dst) }
    }

    /// Write a finite typed block using a validated request selector.
    ///
    /// # Safety
    ///
    /// `dst` must be the data register corresponding to `request`, and the
    /// platform must configure any programmable channel mux.
    pub unsafe fn write_peripheral_with_request<'a, W: DmaWord>(
        &'a mut self,
        src: &'a [W],
        dst: *mut W,
        request: DmaRequest,
    ) -> Transfer<'a, M> {
        self.channel.check_request(request);
        // SAFETY: forwarded caller contract after request validation.
        unsafe { self.write_peripheral_inner(src, dst) }
    }

    unsafe fn write_peripheral_inner<'a, W: DmaWord>(
        &'a mut self,
        src: &'a [W],
        dst: *mut W,
    ) -> Transfer<'a, M> {
        assert!(!src.is_empty() && src.len() <= MAX_PERIPHERAL_TRANSFER);
        self.channel.setup(
            Tcd {
                src: address(src.as_ptr()),
                soff: size_of_word::<W>(),
                attr: attributes::<W>(),
                slast: 0,
                dst: address(dst),
                doff: 0,
                dlast: 0,
                nbytes: core::mem::size_of::<W>() as u32,
                major_count: src.len() as u16,
                csr: TCD_CSR_INTMAJOR | TCD_CSR_DREQ,
                erq: true,
            },
            MODE_ONESHOT,
        );
        Transfer::new(&mut self.channel)
    }

    /// Read a finite typed peripheral stream into memory.
    ///
    /// # Safety
    ///
    /// `src` must be the data register corresponding to `request`, and the
    /// platform must route that request to this channel.
    pub unsafe fn read_peripheral<'a, W: DmaWord>(
        &'a mut self,
        src: *const W,
        dst: &'a mut [W],
    ) -> Transfer<'a, M> {
        // SAFETY: the caller owns request routing and validates the register.
        unsafe { self.read_peripheral_inner(src, dst) }
    }

    /// Read a finite typed stream using a validated request selector.
    ///
    /// # Safety
    ///
    /// `src` must be the data register corresponding to `request`, and the
    /// platform must configure any programmable channel mux.
    pub unsafe fn read_peripheral_with_request<'a, W: DmaWord>(
        &'a mut self,
        src: *const W,
        dst: &'a mut [W],
        request: DmaRequest,
    ) -> Transfer<'a, M> {
        self.channel.check_request(request);
        // SAFETY: forwarded caller contract after request validation.
        unsafe { self.read_peripheral_inner(src, dst) }
    }

    unsafe fn read_peripheral_inner<'a, W: DmaWord>(
        &'a mut self,
        src: *const W,
        dst: &'a mut [W],
    ) -> Transfer<'a, M> {
        assert!(!dst.is_empty() && dst.len() <= MAX_PERIPHERAL_TRANSFER);
        self.channel.setup(
            Tcd {
                src: address(src),
                soff: 0,
                attr: attributes::<W>(),
                slast: 0,
                dst: address(dst.as_mut_ptr()),
                doff: size_of_word::<W>(),
                dlast: 0,
                nbytes: core::mem::size_of::<W>() as u32,
                major_count: dst.len() as u16,
                csr: TCD_CSR_INTMAJOR | TCD_CSR_DREQ,
                erq: true,
            },
            MODE_ONESHOT,
        );
        Transfer::new(&mut self.channel)
    }
}

impl AnyDmaChannel<'_, Async> {
    /// Construct a circular peripheral-to-memory ring.
    ///
    /// # Safety
    ///
    /// `src` must be the data register corresponding to `request`.
    pub unsafe fn read_circular<'a, W: DmaWord>(
        &'a mut self,
        src: *const W,
        buffer: &'a mut [W],
        request: DmaRequest,
    ) -> ReadableRingBuffer<'a, W> {
        self.channel.check_request(request);
        validate_ring(buffer.len());
        ReadableRingBuffer {
            channel: &mut self.channel,
            src,
            buffer,
            request,
            consumed: 0,
            started: false,
        }
    }

    /// Construct a circular memory-to-peripheral ring.
    ///
    /// # Safety
    ///
    /// `dst` must be the data register corresponding to `request`.
    pub unsafe fn write_circular<'a, W: DmaWord>(
        &'a mut self,
        buffer: &'a mut [W],
        dst: *mut W,
        request: DmaRequest,
    ) -> WritableRingBuffer<'a, W> {
        self.channel.check_request(request);
        validate_ring(buffer.len());
        WritableRingBuffer {
            channel: &mut self.channel,
            buffer,
            dst,
            request,
            produced: 0,
            started: false,
        }
    }
}

impl ChannelRegisters {
    fn start_circular<W: DmaWord>(
        &mut self,
        memory: *mut W,
        peripheral: *mut W,
        len: usize,
        request: DmaRequest,
        direction: Direction,
    ) {
        self.check_request(request);
        let bytes = byte_len::<W>(len, MAX_PERIPHERAL_TRANSFER * core::mem::size_of::<W>());
        let rewind = 0u32.wrapping_sub(bytes as u32);
        let (src, soff, slast, dst, doff, dlast) = match direction {
            Direction::MemoryToPeripheral => (
                address(memory),
                size_of_word::<W>(),
                rewind,
                address(peripheral),
                0,
                0,
            ),
            Direction::PeripheralToMemory => (
                address(peripheral),
                0,
                0,
                address(memory),
                size_of_word::<W>(),
                rewind,
            ),
        };
        self.setup(
            Tcd {
                src,
                soff,
                attr: attributes::<W>(),
                slast,
                dst,
                doff,
                dlast,
                nbytes: core::mem::size_of::<W>() as u32,
                major_count: len as u16,
                csr: TCD_CSR_INTHALF | TCD_CSR_INTMAJOR,
                erq: true,
            },
            MODE_CIRCULAR,
        );
    }

    fn progress(&self, capacity: usize) -> usize {
        critical_section::with(|_| {
            let half_irqs = self.state.half_irqs.load(Ordering::Acquire);
            let half = capacity / 2;
            let remaining = (self.ch.read16(self.ch.citer_offset()) as usize).min(capacity);
            let within = capacity - remaining;
            // IRQ count is the stable lap source. Clamp the live position to
            // the half indicated by the last serviced IRQ to avoid counting a
            // concurrently arriving half twice.
            let base = half_irqs.saturating_mul(half);
            let phase_start = (half_irqs % 2) * half;
            base.saturating_add(within.saturating_sub(phase_start).min(half))
        })
    }

    fn register_waker(&self, cx: &Context<'_>) {
        self.state.waker.register(cx.waker());
        if !self.error_irq {
            // Some cores receive completions but lack the controller error line.
            cx.waker().wake_by_ref();
        }
    }

    fn error_status(&self) -> u32 {
        // Read MMIO first, in case the error ISR clears it concurrently.
        self.ch.read32(0x04) | self.state.error_status.load(Ordering::Acquire)
    }

    fn circular_error(&self) -> Option<RingError> {
        let es = self.error_status();
        (es & CH_ES_ERR != 0).then_some(RingError::Dma(Error { raw_es: es }))
    }

    fn halt(&self) {
        self.ch.write32(0x00, 0);
        self.ch.wait_inactive();
        self.ch.write32(0x00, CH_CSR_DONE);
        self.ch.write32(0x08, CH_INT_INT);
        self.ch.write32(0x04, CH_ES_ERR);
        self.state.mode.store(MODE_IDLE, Ordering::Release);
    }

    fn pause(&self) {
        self.ch.write32(0x00, self.error_enable());
        self.ch.wait_inactive();
    }

    fn error_enable(&self) -> u32 {
        if self.error_irq { CH_CSR_EEI } else { 0 }
    }

    fn resume(&self) {
        self.ch.write32(0x00, CH_CSR_ERQ | self.error_enable());
    }

    fn is_running(&self) -> bool {
        self.ch.read32(0x00) & CH_CSR_ERQ != 0
    }
}

impl<M> Drop for AnyDmaChannel<'_, M> {
    fn drop(&mut self) {
        self.channel.halt();
        self.channel.state.detach();
        self.channel
            .state
            .ch
            .store(core::ptr::null_mut(), Ordering::Release);
    }
}

enum Direction {
    MemoryToPeripheral,
    PeripheralToMemory,
}

#[derive(Clone, Copy)]
enum ChainStart {
    Software,
    Peripheral,
}

/// In-flight one-shot DMA transfer.
#[must_use]
pub struct Transfer<'a, M> {
    chain: Option<ChainStart>,
    channel: &'a mut ChannelRegisters,
    _mode: PhantomData<M>,
}

impl<'a, M> Transfer<'a, M> {
    fn new(channel: &'a mut ChannelRegisters) -> Self {
        Self {
            channel,
            chain: None,
            _mode: PhantomData,
        }
    }

    /// Completion status without blocking: `None` while the transfer is still
    /// in flight. Lets a peripheral driver wait on the channel and its own
    /// error flags together.
    pub fn status(&self) -> Option<Result<(), Error>> {
        let es = self.channel.error_status();
        if es & CH_ES_ERR != 0 {
            return Some(Err(Error { raw_es: es }));
        }
        (self.channel.ch.read32(0x00) & CH_CSR_DONE != 0).then_some(Ok(()))
    }

    /// Busy-wait for completion.
    pub fn wait_blocking(self) -> Result<(), Error> {
        loop {
            if let Some(result) = self.status() {
                return result;
            }
        }
    }
}

impl Future for Transfer<'_, Async> {
    type Output = Result<(), Error>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(result) = self.status() {
            return Poll::Ready(result);
        }
        self.channel.register_waker(cx);
        self.status().map_or(Poll::Pending, Poll::Ready)
    }
}

impl<M> Drop for Transfer<'_, M> {
    fn drop(&mut self) {
        match self.chain {
            Some(ChainStart::Software) => {
                // Linked START bits operate independently of ERQ. Wait for
                // the final completion or a hardware error before releasing RAM.
                while self.status().is_none() {
                    core::hint::spin_loop();
                }
            }
            Some(ChainStart::Peripheral) => {
                let ch = self.channel.ch;
                ch.write32(0x00, 0);
                while ch.read32(0x00) & CH_CSR_ACTIVE != 0 {
                    core::hint::spin_loop();
                }
            }
            None => {}
        }
        self.channel.halt();
    }
}

/// Circular peripheral-to-memory consumer.
pub struct ReadableRingBuffer<'a, W: DmaWord> {
    channel: &'a mut ChannelRegisters,
    src: *const W,
    buffer: &'a mut [W],
    request: DmaRequest,
    consumed: usize,
    started: bool,
}

impl<W: DmaWord> ReadableRingBuffer<'_, W> {
    pub(crate) fn register_waker(&self, cx: &Context<'_>) {
        self.channel.register_waker(cx);
    }

    /// Start hardware requests.
    pub fn start(&mut self) {
        if !self.started {
            self.channel.start_circular(
                self.buffer.as_mut_ptr(),
                self.src.cast_mut(),
                self.buffer.len(),
                self.request,
                Direction::PeripheralToMemory,
            );
            self.consumed = 0;
            self.started = true;
        }
    }

    fn produced(&self) -> Result<usize, RingError> {
        if !self.started {
            return Err(RingError::NotStarted);
        }
        if let Some(error) = self.channel.circular_error() {
            return Err(error);
        }
        Ok(self.channel.progress(self.buffer.len()))
    }

    /// Number of unread elements.
    pub fn len(&self) -> Result<usize, RingError> {
        let available = self.produced()?.saturating_sub(self.consumed);
        if available > self.buffer.len() {
            Err(RingError::Overrun)
        } else {
            Ok(available)
        }
    }

    /// Whether no samples are available.
    pub fn is_empty(&self) -> Result<bool, RingError> {
        self.len().map(|len| len == 0)
    }

    /// Read immediately available elements.
    pub fn read(&mut self, output: &mut [W]) -> Result<(usize, usize), RingError> {
        let available = self.len()?;
        let count = available.min(output.len());
        copy_from_ring(self.buffer, self.consumed, &mut output[..count]);
        self.consumed += count;
        Ok((count, available - count))
    }

    /// Wait until all of `output` is filled.
    pub async fn read_exact(&mut self, output: &mut [W]) -> Result<usize, RingError> {
        let mut offset = 0;
        while offset < output.len() {
            let read = poll_fn(|cx| {
                self.channel.register_waker(cx);
                match self.read(&mut output[offset..]) {
                    Ok((0, _)) => Poll::Pending,
                    result => Poll::Ready(result),
                }
            })
            .await?
            .0;
            offset += read;
        }
        self.len()
    }

    /// Return the newest samples, discarding older unread data.
    pub fn read_latest(&mut self, output: &mut [W]) -> Result<usize, RingError> {
        let produced = self.produced()?;
        let count = output.len().min(self.buffer.len()).min(produced);
        self.consumed = produced - count;
        copy_from_ring(self.buffer, self.consumed, &mut output[..count]);
        self.consumed = produced;
        Ok(count)
    }

    /// Ring capacity.
    pub const fn capacity(&self) -> usize {
        self.buffer.len()
    }

    /// Pause after the current minor transfer.
    pub fn pause(&mut self) {
        self.channel.pause();
    }

    /// Resume hardware requests.
    pub fn resume(&mut self) {
        self.channel.resume();
    }

    /// Whether requests are enabled.
    pub fn is_running(&self) -> bool {
        self.channel.is_running()
    }

    /// Stop the ring safely.
    pub async fn stop(&mut self) {
        self.channel.pause();
        self.channel.halt();
        self.started = false;
    }
}

impl<W: DmaWord> Drop for ReadableRingBuffer<'_, W> {
    fn drop(&mut self) {
        self.channel.halt();
    }
}

/// Circular memory-to-peripheral producer.
pub struct WritableRingBuffer<'a, W: DmaWord> {
    channel: &'a mut ChannelRegisters,
    buffer: &'a mut [W],
    dst: *mut W,
    request: DmaRequest,
    produced: usize,
    started: bool,
}

impl<W: DmaWord> WritableRingBuffer<'_, W> {
    /// Fill free ring space before or during operation.
    pub fn write_immediate(&mut self, input: &[W]) -> Result<(usize, usize), RingError> {
        self.write_inner(input, false)
    }

    /// Start after the complete ring has been primed.
    pub fn start(&mut self) {
        assert!(
            self.produced >= self.buffer.len(),
            "prime the complete DMA ring before starting"
        );
        if !self.started {
            self.channel.start_circular(
                self.buffer.as_mut_ptr(),
                self.dst,
                self.buffer.len(),
                self.request,
                Direction::MemoryToPeripheral,
            );
            self.started = true;
        }
    }

    fn consumed(&self) -> Result<usize, RingError> {
        if !self.started {
            return Ok(0);
        }
        if let Some(error) = self.channel.circular_error() {
            return Err(error);
        }
        let consumed = self.channel.progress(self.buffer.len());
        if consumed > self.produced {
            Err(RingError::Underrun)
        } else {
            Ok(consumed)
        }
    }

    /// Number of queued elements.
    pub fn len(&self) -> Result<usize, RingError> {
        Ok(self.produced.saturating_sub(self.consumed()?))
    }

    /// Whether no elements are queued.
    pub fn is_empty(&self) -> Result<bool, RingError> {
        self.len().map(|len| len == 0)
    }

    fn write_inner(
        &mut self,
        input: &[W],
        require_started: bool,
    ) -> Result<(usize, usize), RingError> {
        if require_started && !self.started {
            return Err(RingError::NotStarted);
        }
        let consumed = self.consumed()?;
        let queued = self.produced.saturating_sub(consumed);
        let writable = self.buffer.len().saturating_sub(queued);
        let count = writable.min(input.len());
        copy_into_ring(self.buffer, self.produced, &input[..count]);
        self.produced += count;
        Ok((count, writable - count))
    }

    /// Write to a started ring.
    pub fn write(&mut self, input: &[W]) -> Result<(usize, usize), RingError> {
        self.write_inner(input, true)
    }

    /// Wait until all input is queued.
    pub async fn write_exact(&mut self, input: &[W]) -> Result<usize, RingError> {
        let mut offset = 0;
        while offset < input.len() {
            let written = poll_fn(|cx| {
                self.channel.register_waker(cx);
                match self.write(&input[offset..]) {
                    Ok((0, _)) => Poll::Pending,
                    result => Poll::Ready(result),
                }
            })
            .await?
            .0;
            offset += written;
        }
        self.len()
    }

    /// Ring capacity.
    pub const fn capacity(&self) -> usize {
        self.buffer.len()
    }

    /// Pause after the current minor transfer.
    pub fn pause(&mut self) {
        self.channel.pause();
    }

    /// Resume hardware requests.
    pub fn resume(&mut self) {
        self.channel.resume();
    }

    /// Whether requests are enabled.
    pub fn is_running(&self) -> bool {
        self.channel.is_running()
    }

    /// Stop the ring safely.
    pub async fn stop(&mut self) {
        self.channel.pause();
        self.channel.halt();
        self.started = false;
    }
}

impl<W: DmaWord> Drop for WritableRingBuffer<'_, W> {
    fn drop(&mut self) {
        self.channel.halt();
    }
}

const fn attributes<W: DmaWord>() -> u16 {
    W::WIDTH_LOG2 | (W::WIDTH_LOG2 << 8)
}

const fn size_of_word<W: DmaWord>() -> u16 {
    core::mem::size_of::<W>() as u16
}

fn byte_len<W: DmaWord>(elements: usize, maximum: usize) -> usize {
    let bytes = consortium_core::log::unwrap!(
        elements.checked_mul(core::mem::size_of::<W>()),
        "DMA byte length overflow"
    );
    assert!((1..=maximum).contains(&bytes));
    bytes
}

fn validate_ring(len: usize) {
    assert!(
        (2..=MAX_PERIPHERAL_TRANSFER).contains(&len) && len.is_multiple_of(2),
        "DMA ring length must be even and fit the major-loop counter"
    );
}

fn address<T>(pointer: *const T) -> u32 {
    pointer as usize as u32
}

fn copy_from_ring<W: Copy>(ring: &[W], absolute: usize, output: &mut [W]) {
    for (offset, value) in output.iter_mut().enumerate() {
        *value = ring[(absolute + offset) % ring.len()];
    }
}

fn copy_into_ring<W: Copy>(ring: &mut [W], absolute: usize, input: &[W]) {
    let len = ring.len();
    for (offset, value) in input.iter().copied().enumerate() {
        ring[(absolute + offset) % len] = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::boxed::Box;

    fn channel(
        registers: &mut [u32; 0x4010],
        state: &'static DmaState,
    ) -> AnyDmaChannel<'static, Async> {
        // `registers` stands in for the eDMA3 management page; the `&mut` borrow
        // keeps it alive and unaliased for the returned channel's lifetime.
        AnyDmaChannel::claim(DmaController::Dma3, registers.as_mut_ptr().cast(), 0, state)
    }

    #[test]
    fn shared_lines_stay_enabled_for_the_other_channel() {
        static FIRST: DmaState = DmaState::new();
        static SECOND: DmaState = DmaState::new();
        let completion = Line::steered(128, 2, 226);
        let error = Some(Line::steered(160, 2, 226));
        critical_section::with(|cs| {
            assert_eq!(
                FIRST.track(cs, 1, completion, error),
                [Some(completion), error]
            );
            assert_eq!(SECOND.track(cs, 1, completion, error), [None; 2]);
            assert_eq!(FIRST.untrack(cs), [None; 2]);
            assert_eq!(SECOND.untrack(cs), [Some(completion), error]);
        });
    }

    #[test]
    fn controller_errors_preserve_status_after_acknowledgment() {
        static STATE: DmaState = DmaState::new();
        let mut registers = [0u32; 0x4010];
        let dma = channel(&mut registers, &STATE);
        let ch = dma.channel.ch;
        let status = CH_ES_ERR | 0x20;
        ch.write32(0x04, status);
        STATE.on_error();
        assert_eq!(STATE.error_status.load(Ordering::Acquire), 0);

        ch.write32(0x00, CH_CSR_EEI);
        STATE.on_error();
        assert_eq!(ch.read32(0x04), CH_ES_ERR);
        // Model the write-one-to-clear effect on the fake register.
        ch.write32(0x04, 0);
        assert_eq!(dma.channel.error_status(), status);
    }

    #[test]
    fn halfword_write_programs_width_and_count() {
        static STATE: DmaState = DmaState::new();
        let mut registers = [0u32; 0x4010];
        let mut dma = channel(&mut registers, &STATE);
        let data = [1u16, 2, 3];
        // Use a controller-compatible synthetic request.
        // SAFETY: fake destination is never accessed by hardware.
        let transfer = unsafe {
            dma.write_peripheral_with_request(
                &data,
                0x5000_0000usize as *mut u16,
                DmaRequest::new(DmaController::Dma3, 0),
            )
        };
        let channel = 0x1_0000 / 4;
        assert_eq!(registers[channel + 0x26 / 4] >> 16, 0x0101);
        assert_eq!(registers[channel + 0x28 / 4], 2);
        assert_eq!(registers[channel + 0x36 / 4] >> 16, 3);
        core::mem::forget(transfer);
    }

    #[test]
    #[should_panic(expected = "different eDMA controller")]
    fn rejects_request_from_other_controller() {
        static STATE: DmaState = DmaState::new();
        let mut registers = [0u32; 0x4010];
        let mut dma = channel(&mut registers, &STATE);
        let data = [1u16, 2];
        // SAFETY: the assertion fires before fake MMIO can start a transfer.
        drop(unsafe {
            dma.write_peripheral_with_request(
                &data,
                0x5000_0000usize as *mut u16,
                DmaRequest::new(DmaController::Dma5, 25),
            )
        });
    }

    #[test]
    fn circular_read_rewinds_and_accounts_half_irqs() {
        static STATE: DmaState = DmaState::new();
        let mut registers = [0u32; 0x4010];
        let mut dma = channel(&mut registers, &STATE);
        let mut samples = [0u16; 4];
        let request = DmaRequest::new(DmaController::Dma3, 0);
        // SAFETY: fake source is never accessed by hardware.
        let mut ring =
            unsafe { dma.read_circular(0x5000_0000usize as *const u16, &mut samples, request) };
        ring.start();

        let channel = 0x1_0000 / 4;
        // Model W1C error status after setup cleared it.
        registers[channel + 0x04 / 4] = 0;
        assert_eq!(registers[channel + 0x28 / 4], 2);
        assert_eq!(registers[channel + 0x38 / 4], 0u32.wrapping_sub(8));
        assert_eq!(
            registers[channel + 0x3c / 4] & 0xffff,
            u32::from(TCD_CSR_INTHALF | TCD_CSR_INTMAJOR)
        );

        // Half complete: CITER is the high halfword at offset 0x36.
        registers[channel + 0x34 / 4] = (registers[channel + 0x34 / 4] & 0xffff) | (2 << 16);
        registers[channel + 0x08 / 4] = CH_INT_INT;
        STATE.on_interrupt();
        assert_eq!(ring.len(), Ok(2));

        // Major loop reloads CITER before the completion interrupt.
        registers[channel + 0x34 / 4] = (registers[channel + 0x34 / 4] & 0xffff) | (4 << 16);
        assert_eq!(registers[channel + 0x34 / 4] >> 16, 4);
        STATE.on_interrupt();
        assert_eq!(ring.len(), Ok(4));
    }

    #[test]
    fn dma4_programs_channel_mux_and_stride() {
        static STATE: DmaState = DmaState::new();
        let channel_index = 3usize;
        let mut registers = std::vec![0u32; (0x1_0000 + 4 * 0x8000) / 4];
        // The allocation covers the management page plus every channel page.
        let mut dma = AnyDmaChannel::claim(
            DmaController::Dma4,
            registers.as_mut_ptr().cast(),
            channel_index,
            &STATE,
        );
        let data = [1u16, 2];
        // SAFETY: fake destination is never accessed by hardware.
        let transfer = unsafe {
            dma.write_peripheral_with_request(
                &data,
                0x5000_0000usize as *mut u16,
                DmaRequest::new(DmaController::Dma4, 25),
            )
        };
        let channel = (0x1_0000 + channel_index * 0x8000) / 4;
        assert_eq!(registers[channel + 0x14 / 4], 25);
        assert_eq!(registers[channel + 0x28 / 4], 2);
        core::mem::forget(transfer);
    }

    #[test]
    fn dma5_programs_mux_and_extended_tcd_layout() {
        static STATE: DmaState = DmaState::new();
        let channel_index = 1usize;
        let mut registers = std::vec![0u32; (0x1_0000 + 2 * 0x8000) / 4];
        // The allocation covers the management page plus every channel page.
        let mut dma = AnyDmaChannel::claim(
            DmaController::Dma5,
            registers.as_mut_ptr().cast(),
            channel_index,
            &STATE,
        );
        let data = [1u32, 2, 3];
        // SAFETY: fake destination is never accessed by hardware.
        let transfer = unsafe {
            dma.write_peripheral_with_request(
                &data,
                0x5000_0000usize as *mut u32,
                DmaRequest::new(DmaController::Dma5, 25),
            )
        };
        let channel = (0x1_0000 + channel_index * 0x8000) / 4;
        assert_eq!(registers[0x204 / 4], 25);
        assert_eq!(registers[channel + 0x2c / 4], 4);
        assert_eq!(registers[channel + 0x48 / 4] >> 16, 3);
        core::mem::forget(transfer);
    }
    #[test]
    fn software_scatter_gather_uses_each_controllers_wire_layout() {
        for (controller, csr_word, link_word, dest_word) in [
            (DmaController::Dma3, 7, 6, 4),
            (DmaController::Dma4, 7, 6, 4),
            (DmaController::Dma5, 11, 8, 6),
        ] {
            static STATE: DmaState = DmaState::new();
            let mut image = std::vec![0u32; 0x10100 / 4];
            let mut dma = AnyDmaChannel::claim(controller, image.as_mut_ptr().cast(), 0, &STATE);
            dma.channel.ch.write32(0x10, 0x8000_0000);
            dma.channel.options.priority = Some(Priority::High);
            let storage = Box::leak(Box::new([const { DmaNode::new() }; 3]));
            let mut builder = ScatterGatherBuilder::new(storage);
            let source = [[1u32, 2], [3, 4], [5, 6]];
            let mut destination = [0; 6];
            for (src, dst) in source.iter().zip(destination.chunks_exact_mut(2)) {
                builder.push(src, dst).unwrap();
            }
            let base = 0x2048_1000;
            let stride = core::mem::size_of::<DmaNode>() as u32;
            let misaligned_base = base
                + if controller == DmaController::Dma5 {
                    32
                } else {
                    16
                };
            assert_eq!(
                dma.channel
                    .setup_list(&mut builder.nodes[..builder.len], misaligned_base, None),
                Err(ScatterGatherError::NodePlacement),
            );
            dma.channel
                .setup_list(&mut builder.nodes[..builder.len], base, None)
                .unwrap();
            let ch = dma.channel.ch;
            assert_eq!(ch.read32(0x10), 0x8000_0004);
            assert_eq!(ch.read32(ch.dlast_offset()), base as u32 + stride);
            assert_eq!(ch.read16(ch.tcd_csr_offset()), TCD_CSR_START | TCD_CSR_ESG);
            if controller == DmaController::Dma5 {
                assert_eq!(ch.read32(ch.dlast_offset() + 4), 0);
            }
            let words = core::array::from_fn::<_, 3, _>(|index| {
                builder.nodes[index].words.map(u32::from_le)
            });
            assert_eq!(words[1][link_word], base as u32 + 2 * stride);
            assert_eq!(words[1][csr_word] as u16, TCD_CSR_START | TCD_CSR_ESG);
            assert_eq!(words[2][link_word], 0);
            assert_eq!(words[2][csr_word] as u16, TCD_CSR_START | TCD_CSR_INTMAJOR);
            assert_eq!(words[2][dest_word], words[0][dest_word] + 16);
        }
    }

    #[test]
    fn peripheral_scatter_gather_keeps_requests_enabled_until_the_tail() {
        static STATE: DmaState = DmaState::new();
        let mut image = std::vec![0u32; 0x10100 / 4];
        let mut dma =
            AnyDmaChannel::claim(DmaController::Dma4, image.as_mut_ptr().cast(), 0, &STATE);
        let storage = Box::leak(Box::new([const { DmaNode::new() }; 2]));
        let mut builder = ScatterGatherBuilder::new_with_request(
            storage,
            DmaRequest::new(DmaController::Dma4, 23),
        );
        for _ in 0..2 {
            // SAFETY: the addresses populate fake DMA registers. No DMA runs.
            unsafe {
                builder.push_raw(
                    0x2048_2000 as *const u16,
                    0x4438_0028 as *mut u16,
                    4,
                    true,
                    false,
                )
            }
            .unwrap();
        }
        dma.channel
            .setup_list(
                &mut builder.nodes[..builder.len],
                0x2048_1000,
                builder.request,
            )
            .unwrap();
        let ch = dma.channel.ch;
        assert_eq!(ch.read32(0) & CH_CSR_ERQ, CH_CSR_ERQ);
        assert_eq!(ch.read16(ch.tcd_csr_offset()), TCD_CSR_ESG);
        assert_eq!(
            u32::from_le(builder.nodes[1].words[7]) as u16,
            TCD_CSR_INTMAJOR | TCD_CSR_DREQ
        );
        assert_eq!(ch.read32(ch.nbytes_offset()), 2);
        assert_eq!(ch.read16(ch.citer_offset()), 4);
    }
}
