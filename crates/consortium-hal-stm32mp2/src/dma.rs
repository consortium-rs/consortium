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

//! HPDMA and LPDMA transfers for STM32MP2.
//!
//! The driver supports byte, halfword, and word one-shot transfers plus
//! circular transfers and scatter-gather lists. Applications own RCC/RIF setup and
//! DMA-coherent buffer placement. Bind the selected channel's interrupt to
//! [`InterruptHandler<T>`], keyed by the channel's singleton.
//!
//! [`DmaChannel`] keeps the channel's singleton type, so a driver can require at
//! compile time that the channel serves its request; [`AnyDmaChannel`] forgets
//! it, for the raw `unsafe` API:
//!
//! ```ignore
//! let p = consortium_hal_stm32mp2::init();
//! let mut channel = DmaChannel::new_blocking(p.HPDMA1_Channel0)?;
//! i2c.write_dma(0x50, &bytes, &mut channel)?;
//! ```
//!
//! # Typed requests
//!
//! Each driver module declares one trait per HPDMA request its peripheral raises
//! (`uart::TxDma<T>`, `timer::Dma<T, C>`, …). The generated `peripherals`
//! module implements them from the `consortium-data` signal database for every
//! HPDMA channel. On MP25 the four LPDMA channels serve the separate LPDMA
//! request table.
//!
//! Only cut 2 silicon is supported, where HPDMA requests 166–183 exist; the
//! STM32MP23/25 `init()` refuses cut 1.

use core::future::{Future, poll_fn};
use core::marker::PhantomData;
use core::pin::Pin;
#[cfg(target_has_atomic = "ptr")]
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::{AtomicPtr, AtomicU8, AtomicU32, Ordering, fence};
use core::task::{Context, Poll};

use embassy_hal_internal::Peri;
use embassy_sync::waitqueue::AtomicWaker;
use pac::peripherals::dma_channel::DMA_Channel;
#[cfg(not(target_has_atomic = "ptr"))]
use portable_atomic::AtomicUsize;

use crate::hal::line::Line;
use crate::hal::mode::{Async, Blocking};
use crate::hal::timeout::Timeout;
use crate::interrupt::typelevel::{Binding, Handler, InterruptSignal};
use crate::pac;

const CCR_PRIO_SHIFT: u32 = 22;
const CCR_EN: u32 = 1 << 0;
const CCR_RESET: u32 = 1 << 1;
const CCR_SUSP: u32 = 1 << 2;
const CCR_TCIE: u32 = 1 << 8;
const CCR_HTIE: u32 = 1 << 9;
const CCR_DTEIE: u32 = 1 << 10;
const CCR_ULEIE: u32 = 1 << 11;
const CCR_USEIE: u32 = 1 << 12;
const CCR_SUSPIE: u32 = 1 << 13;
const CCR_ONESHOT_IRQS: u32 = CCR_TCIE | CCR_DTEIE | CCR_ULEIE | CCR_USEIE;
const CCR_IRQ_MASK: u32 = CCR_ONESHOT_IRQS | CCR_HTIE | CCR_SUSPIE;

const CSR_IDLEF: u32 = 1 << 0;
const CSR_TCF: u32 = 1 << 8;
#[cfg(test)]
const CSR_HTF: u32 = 1 << 9;
const CSR_DTEF: u32 = 1 << 10;
const CSR_ULEF: u32 = 1 << 11;
const CSR_USEF: u32 = 1 << 12;
const CSR_SUSPF: u32 = 1 << 13;
const CSR_ERROR_MASK: u32 = CSR_DTEF | CSR_ULEF | CSR_USEF;
const FCR_CLEAR_ALL: u32 = 0x7f00;

const CTR1_SINC: u32 = 1 << 3;
const CTR1_SAP_AHB: u32 = 1 << 14;
const CTR1_DINC: u32 = 1 << 19;
const CTR1_DAP_AHB: u32 = 1 << 30;
const CTR2_SWREQ: u32 = 1 << 9;
const CTR2_DREQ: u32 = 1 << 10;
const CTR2_TCEM_LAST: u32 = 3 << 30;

const CLLR_LA_MASK: u32 = 0x0000_fffc;
const CLLR_ULL: u32 = 1 << 16;
const CLLR_UDA: u32 = 1 << 27;
const CLLR_USA: u32 = 1 << 28;
const CLLR_UB1: u32 = 1 << 29;
const CLLR_UT2: u32 = 1 << 30;
const CLLR_UT1: u32 = 1 << 31;
const CLLR_LINEAR_UPDATES: u32 = CLLR_ULL | CLLR_UDA | CLLR_USA | CLLR_UB1 | CLLR_UT2 | CLLR_UT1;

const MODE_IDLE: u8 = 0;
const MODE_ONESHOT: u8 = 1;
const MODE_CIRCULAR: u8 = 2;

/// Maximum byte length of one HPDMA block.
pub const MAX_TRANSFER: usize = 0xffff;

mod sealed {
    pub trait Sealed {}
    impl Sealed for u8 {}
    impl Sealed for u16 {}
    impl Sealed for u32 {}
}

/// An element type supported by HPDMA.
pub trait DmaWord: sealed::Sealed + Copy + Default {
    #[doc(hidden)]
    const WIDTH_LOG2: u32;
}

impl DmaWord for u8 {
    const WIDTH_LOG2: u32 = 0;
}
impl DmaWord for u16 {
    const WIDTH_LOG2: u32 = 1;
}
impl DmaWord for u32 {
    const WIDTH_LOG2: u32 = 2;
}

/// HPDMA request selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DmaRequest {
    request: u8,
    low_power: bool,
}

impl DmaRequest {
    /// Construct a request from its vendor request number.
    ///
    /// Drivers take their requests from the generated request traits; this is
    /// for the raw `unsafe` [`AnyDmaChannel`] API.
    pub const fn new(request: u8) -> Self {
        Self {
            request,
            low_power: false,
        }
    }

    /// Construct a request from the LPDMA request table.
    pub const fn new_lpdma(request: u8) -> Self {
        Self {
            request,
            low_power: true,
        }
    }

    /// Raw request number in its controller's table.
    pub const fn raw(self) -> u8 {
        self.request
    }
}

/// Arbitration priority for subsequent transfers on this channel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[repr(u8)]
pub enum Priority {
    /// Low priority, low weight.
    #[default]
    Low,
    /// Low priority, medium weight.
    Medium,
    /// Low priority, high weight.
    High,
    /// High priority.
    VeryHigh,
}

/// Options applied when a transfer starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub struct TransferOptions {
    /// `None` uses the reset priority and weight.
    pub priority: Option<Priority>,
}

/// DMA transfer error carrying the raw channel status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Error {
    pub raw_sr: u32,
}

/// Ring-buffer synchronization error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum RingError {
    Dma(Error),
    Overrun,
    Underrun,
    NotStarted,
}

/// Per-channel state shared with the channel IRQ.
///
/// One `static` per channel singleton is created by `impl_dma_channel` and
/// reached through the instance type, so callers never supply or name it.
pub struct DmaState {
    ch: AtomicPtr<()>,
    mode: AtomicU8,
    complete_count: AtomicUsize,
    error_status: AtomicU32,
    waker: AtomicWaker,
}

impl DmaState {
    /// Create empty state suitable for a `static`.
    ///
    /// No `Default` impl: the only states that exist are the per-channel
    /// `static`s the instance bindings create.
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self {
            ch: AtomicPtr::new(core::ptr::null_mut()),
            mode: AtomicU8::new(MODE_IDLE),
            complete_count: AtomicUsize::new(0),
            error_status: AtomicU32::new(0),
            waker: AtomicWaker::new(),
        }
    }

    /// Clear pending flags, account for circular laps, and wake the waiter.
    fn on_interrupt(&self) {
        let ptr = self.ch.load(Ordering::Acquire);
        if ptr.is_null() {
            return;
        }
        // SAFETY: installed by `AnyDmaChannel::new` for the channel owning this state.
        let ch = unsafe { DMA_Channel::from_ptr(ptr) };
        let sr = ch.CSR().read();
        let pending = sr & ch.CCR().read() & CCR_IRQ_MASK;
        if pending == 0 {
            return;
        }
        let mode = self.mode.load(Ordering::Acquire);
        if mode == MODE_CIRCULAR {
            if pending & CSR_ERROR_MASK != 0 {
                self.error_status.store(sr, Ordering::Release);
            }
            // Keep SUSPF asserted until the waiter observes that suspension
            // completed. Resume explicitly clears it.
            ch.CFCR().write_value(pending & !CSR_SUSPF);
            if pending & CSR_SUSPF != 0 {
                // Leave status for the waiter, but stop the level-triggered IRQ.
                ch.CCR().write_value(ch.CCR().read() & !CCR_SUSPIE);
            }
            if pending & CSR_TCF != 0 {
                self.complete_count.fetch_add(1, Ordering::AcqRel);
            }
        } else if mode == MODE_ONESHOT {
            // Leave completion or error latched for Transfer::status().
            critical_section::with(|_| {
                ch.CCR().write_value(ch.CCR().read() & !CCR_ONESHOT_IRQS);
            });
        } else {
            return;
        }
        self.waker.wake();
    }
}

/// One HPDMA or LPDMA linked-list node supplied by the caller.
#[repr(C, align(4))]
#[derive(Debug, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct DmaNode {
    tr1: u32,
    tr2: u32,
    br1: u32,
    sar: u32,
    dar: u32,
    llr: u32,
}

impl DmaNode {
    /// Create an empty node suitable for static initialization.
    pub const fn new() -> Self {
        Self {
            tr1: 0,
            tr2: 0,
            br1: 0,
            sar: 0,
            dar: 0,
            llr: 0,
        }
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
    /// The segment length is zero, mismatched, or exceeds the block limit.
    InvalidLength,
    /// A hardware request needs exactly one fixed peripheral address.
    InvalidDirection,
    /// The nodes must be aligned and fit within a single 64 KiB DMA window.
    NodePlacement,
    /// The hardware request is from the other DMA controller's table.
    WrongController,
}

/// Build a finite, run-to-completion list in caller-provided storage.
///
/// Each node describes independent source and destination ranges. Splitting a
/// destination into disjoint slices lets several nodes gather into one buffer.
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
        // SAFETY: The slices cover the whole transfer with exclusive destination access.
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
        let bytes = len
            .checked_mul(core::mem::size_of::<W>())
            .filter(|bytes| (1..=MAX_TRANSFER).contains(bytes))
            .ok_or(ScatterGatherError::InvalidLength)?;
        let (port, request) = match self.request {
            None => (0, CTR2_SWREQ),
            Some(request) if increment_source && !increment_destination => (
                if request.low_power { 0 } else { CTR1_DAP_AHB },
                CTR2_DREQ | u32::from(request.raw()),
            ),
            Some(request) if !increment_source && increment_destination => (
                if request.low_power { 0 } else { CTR1_SAP_AHB },
                u32::from(request.raw()),
            ),
            Some(_) => return Err(ScatterGatherError::InvalidDirection),
        };
        let node = self
            .nodes
            .get_mut(self.len)
            .ok_or(ScatterGatherError::Full)?;
        *node = DmaNode {
            tr1: widths::<W>()
                | port
                | (u32::from(increment_source) * CTR1_SINC)
                | (u32::from(increment_destination) * CTR1_DINC),
            tr2: request | CTR2_TCEM_LAST,
            br1: bytes as u32,
            sar: address(src),
            dar: address(dst),
            llr: 0,
        };
        self.len += 1;
        Ok(())
    }

    /// Start the list. The transfer completes after the last node.
    ///
    /// # Safety
    /// Place descriptors and buffers in DMA-coherent RAM visible to the
    /// channel's CID. Keep the transfer guard alive until completion or drop
    /// it to stop the channel before accessing its buffers.
    pub unsafe fn start<'run, M>(
        &'run mut self,
        channel: &'run mut AnyDmaChannel<'_, M>,
    ) -> Result<Transfer<'run, M>, ScatterGatherError> {
        if self
            .request
            .is_some_and(|request| request.low_power != channel.channel.low_power)
        {
            return Err(ScatterGatherError::WrongController);
        }
        let nodes = &mut self.nodes[..self.len];
        let base = nodes.as_ptr() as usize;
        channel.channel.setup_list(nodes, base)?;
        Ok(Transfer::new(&mut channel.channel))
    }
}

/// Platform-owned hardware configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HwConfig;

/// Crate-internal half of [`Instance`]: visible to the generated bindings that
/// implement it, sealed against downstream crates.
pub(crate) trait SealedInstance {
    /// This channel's register page, at its database-resolved base.
    fn regs() -> DMA_Channel;
    /// This channel's dedicated interrupt state.
    fn state() -> &'static DmaState;
}

::consortium_hal::lines! {
    /// Interrupt lines of an HPDMA/LPDMA channel.
    pub struct Lines {
        /// The channel's own line.
        ch,
    }
}

/// One HPDMA/LPDMA channel the [`AnyDmaChannel`] driver can claim.
///
/// Implemented by the generated per-channel singletons; sealed so the channel
/// page stays single-sourced from the chip database.
#[allow(private_bounds)]
pub trait Instance:
    SealedInstance + crate::rcc::Clocked + consortium_hal::Instance<Hw = HwConfig>
{
    /// Every interrupt line this instance raises toward this core.
    const LINES: Lines;
    /// Whether this channel belongs to LPDMA.
    const LOW_POWER: bool;
}

/// A channel on one of the high-performance DMA controllers.
pub trait HpdmaChannel: Instance {}

/// Bind a generated channel singleton to this driver. Invoked only by the
/// generated `peripherals` module.
macro_rules! impl_dma_channel {
    ($instance:ident, $base:expr, $lines:tt) => {
        crate::dma::impl_dma_channel!(@instance $instance, $base, $lines, false);
        impl crate::dma::HpdmaChannel for crate::peripherals::$instance {}
    };
    ($instance:ident, $base:expr, Lpdma, $lines:tt) => {
        crate::dma::impl_dma_channel!(@instance $instance, $base, $lines, true);
    };
    (@instance $instance:ident, $base:expr, $lines:tt, $low_power:expr) => {
        ::consortium_hal::impl_signals!(crate, dma, $instance, $lines);

        impl crate::dma::SealedInstance for crate::peripherals::$instance {
            #[inline]
            fn regs() -> crate::pac::peripherals::dma_channel::DMA_Channel {
                // SAFETY: `$base` is this channel's page as extracted from the
                // chip database, and the singleton this impl is keyed to can be
                // held by only one driver at a time.
                unsafe {
                    crate::pac::peripherals::dma_channel::DMA_Channel::from_ptr($base as *mut ())
                }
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
            const LINES: crate::dma::Lines =
                ::consortium_hal::lines_value!(crate::dma::Lines $lines);
            const LOW_POWER: bool = $low_power;
        }
    };
}
pub(crate) use impl_dma_channel;

/// Read a DMA channel's live CID filter without reconfiguring the channel.
#[cfg(all(target_arch = "arm", target_os = "none"))]
pub fn cid_of<T: Instance>(_channel: &Peri<'_, T>) -> crate::rif::CidFilter {
    crate::rif::dma_cid(T::regs())
}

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
            message = "`{T}` has no such DMA request on this chip",
            label = "this DMA channel cannot serve the request",
            note = "HPDMA and LPDMA route requests from separate tables; check the chip's reference manual"
        )]
        pub trait $name<T $(, $extra: $bound)?>: crate::dma::Instance {
            /// The controller-specific request line.
            const REQUEST: crate::dma::DmaRequest;
        }
    };
}
pub(crate) use dma_trait;

/// Implement a request trait for channels on the selected DMA controller. Invoked only by the
/// generated `peripherals` module.
macro_rules! dma_trait_impl {
    ($module:ident :: $trait:ident, $peri:ident $([$extra:path])?, Hpdma, $request:expr) => {
        impl<C: crate::dma::HpdmaChannel> crate::$module::$trait<crate::peripherals::$peri $(, $extra)?>
            for C
        {
            const REQUEST: crate::dma::DmaRequest = crate::dma::DmaRequest::new($request);
        }
    };
    ($module:ident :: $trait:ident, $peri:ident $([$extra:path])?, Lpdma, $request:expr) => {
        crate::dma::dma_trait_impl!(@lpdma [LPDMA_Channel0, LPDMA_Channel1, LPDMA_Channel2, LPDMA_Channel3], $module::$trait, $peri $([$extra])?, $request);
    };
    (@lpdma [$channel:ident $(, $rest:ident)*], $module:ident :: $trait:ident, $peri:ident $([$extra:path])?, $request:expr) => {
        impl crate::$module::$trait<crate::peripherals::$peri $(, $extra)?> for crate::peripherals::$channel {
            const REQUEST: crate::dma::DmaRequest = crate::dma::DmaRequest::new_lpdma($request);
        }
        crate::dma::dma_trait_impl!(@lpdma [$($rest),*], $module::$trait, $peri $([$extra])?, $request);
    };
    (@lpdma [], $module:ident :: $trait:ident, $peri:ident $([$extra:path])?, $request:expr) => {};

}
pub(crate) use dma_trait_impl;

/// Exclusive handle to one DMA channel that remembers which singleton it is.
///
/// Drivers take `&mut DmaChannel<'_, D, Async>` with a request bound on `D`, such as
/// `D: i2c::TxDma<T>`, so passing a channel that cannot serve the request fails
/// to compile. Every [`AnyDmaChannel`] method is reachable through `Deref`,
/// including the raw `unsafe` peripheral transfers.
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
    /// use consortium_hal_stm32mp2::dma::DmaChannel;
    /// use consortium_hal_stm32mp2::{Assigned, peripherals::HPDMA1_Channel0};
    ///
    /// async fn copy(peri: Assigned<'_, HPDMA1_Channel0>, src: &[u8], dst: &mut [u8]) {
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
        AnyDmaChannel::new_blocking(peri).map(Self::from_inner)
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
    /// Claim a channel for interrupt-driven transfers.
    pub fn new(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, D>>,
        irqs: impl Binding<D::Interrupt, InterruptHandler<D>>,
    ) -> Result<Self, crate::claim::ClaimError>
    where
        D: 'd,
    {
        AnyDmaChannel::new(peri, irqs).map(Self::from_inner)
    }

    /// Initialize with a raw singleton and explicit hardware settings.
    ///
    /// # Safety
    ///
    /// The singleton must have its platform access grants, clock, and resources
    /// configured as specified by `hw`.
    pub unsafe fn new_raw(
        peri: Peri<'d, D>,
        _hw: HwConfig,
        irqs: impl Binding<D::Interrupt, InterruptHandler<D>>,
    ) -> Result<Self, crate::claim::ClaimError> {
        // SAFETY: The caller supplies the configuration for this DMA channel.
        unsafe { AnyDmaChannel::new_raw(peri, _hw, irqs) }.map(Self::from_inner)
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
    channel: ChannelRegisters,
    line: Option<Line>,
    /// The controller's RCC gate, released after [`Drop`] has halted the
    /// channel. `None` on the CM0+, whose clock gate is managed by the platform,
    /// and in fake-register tests.
    _claim: Option<crate::claim::Claim>,
    _lifetime: PhantomData<(&'d mut (), M)>,
}

struct ChannelRegisters {
    ch: DMA_Channel,
    interrupts: bool,
    options: TransferOptions,
    low_power: bool,
    state: &'static DmaState,
}

impl<'d> AnyDmaChannel<'d, Blocking> {
    /// Claim a channel for polling without installing an interrupt binding.
    pub fn new_blocking<T: Instance + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
    ) -> Result<Self, crate::claim::ClaimError> {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        crate::rif::require_dma(T::regs()).map_err(|_| crate::claim::ClaimError::NotGranted)?;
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
    /// Claim a channel with a binding for completion and transfer errors.
    pub fn new<T: Instance + InterruptSignal<signal::ch> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
    ) -> Result<Self, crate::claim::ClaimError> {
        #[cfg(all(target_arch = "arm", target_os = "none"))]
        crate::rif::require_dma(T::regs()).map_err(|_| crate::claim::ClaimError::NotGranted)?;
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
    pub unsafe fn new_raw<T: Instance + InterruptSignal<signal::ch>>(
        peri: Peri<'d, T>,
        _hw: HwConfig,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
    ) -> Result<Self, crate::claim::ClaimError> {
        let mut driver = Self::new_inner(peri)?;
        driver.channel.interrupts = true;
        driver
            .channel
            .state
            .ch
            .store(driver.channel.ch.as_ptr(), Ordering::Release);
        driver.line = Some(T::LINE);
        // SAFETY: the binding proves the vector calls the channel's handler.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(driver)
    }

    #[cfg(test)]
    pub(crate) fn over(ch: DMA_Channel, state: &'static DmaState) -> Self {
        state.ch.store(ch.as_ptr(), Ordering::Release);
        Self {
            channel: ChannelRegisters {
                ch,
                state,
                interrupts: true,
                options: TransferOptions::default(),
                low_power: false,
            },
            line: None,
            _claim: None,
            _lifetime: PhantomData,
        }
    }
}

impl<'d, M> AnyDmaChannel<'d, M> {
    fn new_inner<T: Instance>(_peri: Peri<'d, T>) -> Result<Self, crate::claim::ClaimError> {
        #[cfg(feature = "stm32mp25x")]
        let core_owns_no_gate = T::LOW_POWER && crate::claim::is_cortex_m0_plus();
        #[cfg(not(feature = "stm32mp25x"))]
        let core_owns_no_gate = false;
        let claim = if core_owns_no_gate {
            None
        } else {
            Some(crate::claim::enable::<T>()?)
        };
        let channel = ChannelRegisters {
            ch: T::regs(),
            state: T::state(),
            interrupts: false,
            options: TransferOptions::default(),
            low_power: T::LOW_POWER,
        };
        channel.halt();
        Ok(Self {
            channel,
            line: None,
            _claim: claim,
            _lifetime: PhantomData,
        })
    }
}

impl ChannelRegisters {
    fn check_request(&self, request: DmaRequest) {
        assert_eq!(
            self.low_power, request.low_power,
            "DMA request belongs to another controller"
        );
    }

    fn port_selection(&self, tr1: u32) -> u32 {
        if self.low_power {
            tr1 & !(CTR1_SAP_AHB | CTR1_DAP_AHB)
        } else {
            tr1
        }
    }

    fn enable(&self, interrupts: u32, mode: u8) {
        self.state.mode.store(mode, Ordering::Release);
        fence(Ordering::SeqCst);
        self.ch.CCR().write_value(
            CCR_EN
                | interrupts
                | ((self.options.priority.unwrap_or_default() as u32) << CCR_PRIO_SHIFT),
        );
    }

    fn prepare(&mut self) {
        self.halt();
        self.ch.CFCR().write_value(FCR_CLEAR_ALL);
        self.state.complete_count.store(0, Ordering::Release);
        self.state.error_status.store(0, Ordering::Release);
    }

    fn setup_list(&mut self, nodes: &mut [DmaNode], base: usize) -> Result<(), ScatterGatherError> {
        if nodes.is_empty() {
            return Err(ScatterGatherError::Empty);
        }
        let stride = core::mem::size_of::<DmaNode>();
        if !base.is_multiple_of(core::mem::align_of::<DmaNode>())
            || (base & 0xffff) + core::mem::size_of_val(nodes) > 0x1_0000
        {
            return Err(ScatterGatherError::NodePlacement);
        }
        let len = nodes.len();
        for (index, node) in nodes.iter_mut().enumerate() {
            node.llr = if index + 1 == len {
                0
            } else {
                ((base + (index + 1) * stride) as u32 & CLLR_LA_MASK) | CLLR_LINEAR_UPDATES
            };
        }
        self.prepare();
        self.ch.CLBAR().write_value(base as u32 & 0xffff_0000);
        let head = &nodes[0];
        self.ch.CTR1().write_value(self.port_selection(head.tr1));
        self.ch.CTR2().write_value(head.tr2);
        self.ch.CBR1().write_value(head.br1);
        self.ch.CSAR().write_value(head.sar);
        self.ch.CDAR().write_value(head.dar);
        self.ch.CLLR().write_value(head.llr);
        self.enable(
            if self.interrupts { CCR_ONESHOT_IRQS } else { 0 },
            MODE_ONESHOT,
        );
        Ok(())
    }

    fn setup(&mut self, src: u32, dst: u32, bytes: usize, tr1: u32, tr2: u32) {
        assert!((1..=MAX_TRANSFER).contains(&bytes));
        self.prepare();
        self.ch.CTR1().write_value(self.port_selection(tr1));
        self.ch.CTR2().write_value(tr2);
        self.ch.CBR1().write_value(bytes as u32);
        self.ch.CSAR().write_value(src);
        self.ch.CDAR().write_value(dst);
        self.ch.CLLR().write_value(0);
        self.enable(
            if self.interrupts { CCR_ONESHOT_IRQS } else { 0 },
            MODE_ONESHOT,
        );
    }
}

impl<M> AnyDmaChannel<'_, M> {
    /// Apply options to subsequently started transfers on this channel.
    pub fn set_transfer_options(&mut self, options: TransferOptions) {
        self.channel.options = options;
    }

    /// Copy one equal-length block using a software request.
    pub fn mem_to_mem<'a, W: DmaWord>(
        &'a mut self,
        src: &'a [W],
        dst: &'a mut [W],
    ) -> Transfer<'a, M> {
        assert!(!src.is_empty() && src.len() == dst.len());
        let bytes = byte_len::<W>(src.len());
        let tr1 = widths::<W>() | CTR1_SINC | CTR1_DINC;
        self.channel.setup(
            address(src.as_ptr()),
            address(dst.as_mut_ptr()),
            bytes,
            tr1,
            CTR2_SWREQ,
        );
        Transfer::new(&mut self.channel)
    }

    /// Write a finite memory block to a peripheral.
    ///
    /// # Safety
    ///
    /// `dst` must be a DMA-capable register matching `W` and `request`.
    pub unsafe fn write_peripheral<'a, W: DmaWord>(
        &'a mut self,
        src: &'a [W],
        dst: *mut W,
        request: DmaRequest,
    ) -> Transfer<'a, M> {
        assert!(!src.is_empty());
        self.channel.check_request(request);
        self.channel.setup(
            address(src.as_ptr()),
            address(dst),
            byte_len::<W>(src.len()),
            widths::<W>() | CTR1_SINC | CTR1_DAP_AHB,
            CTR2_DREQ | request.raw() as u32,
        );
        Transfer::new(&mut self.channel)
    }

    /// Read a finite peripheral block into memory.
    ///
    /// # Safety
    ///
    /// `src` must be a DMA-capable register matching `W` and `request`.
    pub unsafe fn read_peripheral<'a, W: DmaWord>(
        &'a mut self,
        src: *const W,
        dst: &'a mut [W],
        request: DmaRequest,
    ) -> Transfer<'a, M> {
        assert!(!dst.is_empty());
        self.channel.check_request(request);
        self.channel.setup(
            address(src),
            address(dst.as_mut_ptr()),
            byte_len::<W>(dst.len()),
            widths::<W>() | CTR1_DINC | CTR1_SAP_AHB,
            request.raw() as u32,
        );
        Transfer::new(&mut self.channel)
    }
}

impl AnyDmaChannel<'_, Async> {
    /// Construct a circular peripheral-to-memory ring.
    ///
    /// # Safety
    ///
    /// `src` must be the data register associated with `request`.
    pub unsafe fn read_circular<'a, W: DmaWord>(
        &'a mut self,
        src: *const W,
        buffer: &'a mut [W],
        request: DmaRequest,
        node: &'a mut DmaNode,
    ) -> ReadableRingBuffer<'a, W> {
        assert!(buffer.len() >= 2 && buffer.len().is_multiple_of(2));
        ReadableRingBuffer {
            channel: &mut self.channel,
            src,
            buffer,
            request,
            node,
            consumed: 0,
            started: false,
        }
    }

    /// Construct a circular memory-to-peripheral ring.
    ///
    /// # Safety
    ///
    /// `dst` must be the data register associated with `request`.
    pub unsafe fn write_circular<'a, W: DmaWord>(
        &'a mut self,
        buffer: &'a mut [W],
        dst: *mut W,
        request: DmaRequest,
        node: &'a mut DmaNode,
    ) -> WritableRingBuffer<'a, W> {
        assert!(buffer.len() >= 2 && buffer.len().is_multiple_of(2));
        WritableRingBuffer {
            channel: &mut self.channel,
            buffer,
            dst,
            request,
            node,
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
        node: &mut DmaNode,
    ) {
        self.check_request(request);
        let bytes = byte_len::<W>(len);
        let (sar, dar, tr1, tr2) = match direction {
            Direction::MemoryToPeripheral => (
                address(memory),
                address(peripheral),
                widths::<W>() | CTR1_SINC | CTR1_DAP_AHB,
                CTR2_DREQ | request.raw() as u32,
            ),
            Direction::PeripheralToMemory => (
                address(peripheral),
                address(memory),
                widths::<W>() | CTR1_DINC | CTR1_SAP_AHB,
                request.raw() as u32,
            ),
        };
        let tr1 = self.port_selection(tr1);
        let node_addr = address(node as *mut DmaNode);
        assert!((node_addr & 0xffff) as usize + core::mem::size_of::<DmaNode>() <= 0x1_0000);
        let link = (node_addr & CLLR_LA_MASK) | CLLR_LINEAR_UPDATES;
        *node = DmaNode {
            tr1,
            tr2,
            br1: bytes as u32,
            sar,
            dar,
            llr: link,
        };

        self.prepare();
        self.ch.CLBAR().write_value(node_addr & 0xffff_0000);
        self.ch.CTR1().write_value(tr1);
        self.ch.CTR2().write_value(tr2);
        self.ch.CBR1().write_value(bytes as u32);
        self.ch.CSAR().write_value(sar);
        self.ch.CDAR().write_value(dar);
        self.ch.CLLR().write_value(link);
        self.enable(CCR_IRQ_MASK, MODE_CIRCULAR);
    }

    fn remaining<W: DmaWord>(&self) -> usize {
        (self.ch.CBR1().read() as usize & 0xffff) / core::mem::size_of::<W>()
    }

    fn progress<W: DmaWord>(&self, capacity: usize) -> usize {
        critical_section::with(|_| {
            let laps = self.state.complete_count.load(Ordering::Acquire);
            let remaining = self.remaining::<W>().min(capacity);
            laps.saturating_mul(capacity)
                .saturating_add(capacity - remaining)
        })
    }

    fn register_waker(&self, cx: &Context<'_>) {
        self.state.waker.register(cx.waker());
    }

    fn circular_error(&self) -> Option<RingError> {
        let sr = self.state.error_status.load(Ordering::Acquire);
        (sr & CSR_ERROR_MASK != 0).then_some(RingError::Dma(Error { raw_sr: sr }))
    }

    fn pause(&self) {
        self.ch.CCR().write_value(self.ch.CCR().read() | CCR_SUSP);
    }

    fn resume(&self) {
        self.ch.CFCR().write_value(CSR_SUSPF);
        self.ch
            .CCR()
            .write_value((self.ch.CCR().read() & !CCR_SUSP) | CCR_EN | CCR_IRQ_MASK);
    }

    fn is_running(&self) -> bool {
        let sr = self.ch.CSR().read();
        self.ch.CCR().read() & CCR_EN != 0 && sr & (CSR_IDLEF | CSR_SUSPF) == 0
    }

    fn halt(&self) {
        let ccr = self.ch.CCR().read();
        if ccr & CCR_EN != 0 && self.ch.CSR().read() & CSR_IDLEF == 0 {
            self.ch.CCR().write_value(ccr | CCR_SUSP);
            // Bounded: a channel whose bus master never acknowledges the
            // suspend is reset below regardless, which is all a halt can do.
            let _ = Timeout::DEFAULT.spin(|| {
                (self.ch.CSR().read() & (CSR_SUSPF | CSR_TCF | CSR_IDLEF) != 0).then_some(())
            });
            self.ch.CCR().write_value(ccr | CCR_SUSP | CCR_RESET);
        }
        self.ch.CFCR().write_value(FCR_CLEAR_ALL);
        self.ch.CCR().write_value(0);
        self.state.mode.store(MODE_IDLE, Ordering::Release);
    }
}

impl<M> Drop for AnyDmaChannel<'_, M> {
    fn drop(&mut self) {
        self.channel.halt();
        if let Some(line) = self.line {
            crate::interrupt::disable_line(line);
        }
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

/// In-flight one-shot DMA transfer.
#[must_use]
pub struct Transfer<'a, M> {
    channel: &'a mut ChannelRegisters,
    _mode: PhantomData<M>,
}

impl<'a, M> Transfer<'a, M> {
    fn new(channel: &'a mut ChannelRegisters) -> Self {
        Self {
            channel,
            _mode: PhantomData,
        }
    }

    /// Completion status without blocking: `None` while the transfer is still
    /// in flight. Lets a peripheral driver wait on the channel and its own
    /// error flags together, since a peripheral that stops requesting (a
    /// NACKed I2C target) would otherwise leave the channel waiting forever.
    pub fn status(&self) -> Option<Result<(), Error>> {
        let sr = self.channel.ch.CSR().read();
        if sr & CSR_ERROR_MASK != 0 {
            return Some(Err(Error { raw_sr: sr }));
        }
        (sr & CSR_TCF != 0).then_some(Ok(()))
    }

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
        self.channel.state.waker.register(cx.waker());
        // Setup arms completion and error IRQs. Recheck the latched status in
        // case an IRQ arrived before the waker was registered.
        self.status().map_or(Poll::Pending, Poll::Ready)
    }
}

impl<M> Drop for Transfer<'_, M> {
    fn drop(&mut self) {
        self.channel.halt();
    }
}

/// Circular peripheral-to-memory consumer.
pub struct ReadableRingBuffer<'a, W: DmaWord> {
    channel: &'a mut ChannelRegisters,
    src: *const W,
    buffer: &'a mut [W],
    request: DmaRequest,
    node: &'a mut DmaNode,
    consumed: usize,
    started: bool,
}

impl<W: DmaWord> ReadableRingBuffer<'_, W> {
    pub(crate) fn register_waker(&self, cx: &Context<'_>) {
        self.channel.register_waker(cx);
    }

    pub fn start(&mut self) {
        if !self.started {
            self.channel.start_circular(
                self.buffer.as_mut_ptr(),
                self.src.cast_mut(),
                self.buffer.len(),
                self.request,
                Direction::PeripheralToMemory,
                self.node,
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
        Ok(self.channel.progress::<W>(self.buffer.len()))
    }

    pub fn len(&self) -> Result<usize, RingError> {
        let available = self.produced()?.saturating_sub(self.consumed);
        if available > self.buffer.len() {
            Err(RingError::Overrun)
        } else {
            Ok(available)
        }
    }

    pub fn is_empty(&self) -> Result<bool, RingError> {
        self.len().map(|length| length == 0)
    }

    pub fn read(&mut self, output: &mut [W]) -> Result<(usize, usize), RingError> {
        let available = self.len()?;
        let count = available.min(output.len());
        copy_from_ring(self.buffer, self.consumed, &mut output[..count]);
        self.consumed += count;
        Ok((count, available - count))
    }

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

    pub fn read_latest(&mut self, output: &mut [W]) -> Result<usize, RingError> {
        let produced = self.produced()?;
        let count = output.len().min(self.buffer.len()).min(produced);
        self.consumed = produced - count;
        copy_from_ring(self.buffer, self.consumed, &mut output[..count]);
        self.consumed = produced;
        Ok(count)
    }

    pub const fn capacity(&self) -> usize {
        self.buffer.len()
    }

    pub fn pause(&mut self) {
        self.channel.pause();
    }

    pub fn resume(&mut self) {
        self.channel.resume();
    }

    pub fn is_running(&self) -> bool {
        self.channel.is_running()
    }

    pub async fn stop(&mut self) {
        self.channel.pause();
        poll_fn(|cx| {
            self.channel.register_waker(cx);
            if self.channel.is_running() {
                Poll::Pending
            } else {
                Poll::Ready(())
            }
        })
        .await;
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
    node: &'a mut DmaNode,
    produced: usize,
    started: bool,
}

impl<W: DmaWord> WritableRingBuffer<'_, W> {
    /// Fill unused ring slots before or during operation.
    pub fn write_immediate(&mut self, input: &[W]) -> Result<(usize, usize), RingError> {
        self.write_inner(input, false)
    }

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
                self.node,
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
        let consumed = self.channel.progress::<W>(self.buffer.len());
        if consumed > self.produced {
            Err(RingError::Underrun)
        } else {
            Ok(consumed)
        }
    }

    pub fn len(&self) -> Result<usize, RingError> {
        Ok(self.produced.saturating_sub(self.consumed()?))
    }

    pub fn is_empty(&self) -> Result<bool, RingError> {
        self.len().map(|length| length == 0)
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

    pub fn write(&mut self, input: &[W]) -> Result<(usize, usize), RingError> {
        self.write_inner(input, true)
    }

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

    pub const fn capacity(&self) -> usize {
        self.buffer.len()
    }

    pub fn pause(&mut self) {
        self.channel.pause();
    }

    pub fn resume(&mut self) {
        self.channel.resume();
    }

    pub fn is_running(&self) -> bool {
        self.channel.is_running()
    }

    pub async fn stop(&mut self) {
        self.channel.pause();
        poll_fn(|cx| {
            self.channel.register_waker(cx);
            if self.channel.is_running() {
                Poll::Pending
            } else {
                Poll::Ready(())
            }
        })
        .await;
        self.channel.halt();
        self.started = false;
    }
}

impl<W: DmaWord> Drop for WritableRingBuffer<'_, W> {
    fn drop(&mut self) {
        self.channel.halt();
    }
}

const fn widths<W: DmaWord>() -> u32 {
    W::WIDTH_LOG2 | (W::WIDTH_LOG2 << 16)
}

fn byte_len<W: DmaWord>(elements: usize) -> usize {
    let bytes = consortium_core::log::unwrap!(
        elements.checked_mul(core::mem::size_of::<W>()),
        "DMA byte length overflow"
    );
    assert!((1..=MAX_TRANSFER).contains(&bytes));
    bytes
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
        registers: &mut [u32; 128],
        state: &'static DmaState,
    ) -> AnyDmaChannel<'static, Async> {
        // SAFETY: fake MMIO is exclusively owned by this test.
        // SAFETY: `registers` is word-aligned, covers every offset the driver
        // touches, and outlives the channel built over it.
        let ch = unsafe { DMA_Channel::from_ptr(registers.as_mut_ptr().cast()) };
        AnyDmaChannel::over(ch, state)
    }

    #[test]
    fn halfword_write_sets_width_ports_and_byte_count() {
        static STATE: DmaState = DmaState::new();
        let mut registers = [0u32; 128];
        // Mark idle so setup can reset without waiting.
        registers[0x10 / 4] = CSR_IDLEF;
        let mut dma = channel(&mut registers, &STATE);
        let data = [1u16, 2, 3];
        // SAFETY: fake destination is never dereferenced by hardware.
        let transfer = unsafe {
            dma.write_peripheral(&data, 0x5000_0000usize as *mut u16, DmaRequest::new(84))
        };
        assert_eq!(
            registers[0x40 / 4],
            1 | (1 << 16) | CTR1_SINC | CTR1_DAP_AHB
        );
        assert_eq!(registers[0x44 / 4], CTR2_DREQ | 84);
        assert_eq!(registers[0x48 / 4], 6);
        core::mem::forget(transfer);
    }

    #[test]
    fn word_read_sets_source_ahb_port() {
        static STATE: DmaState = DmaState::new();
        let mut registers = [0u32; 128];
        registers[0x10 / 4] = CSR_IDLEF;
        let mut dma = channel(&mut registers, &STATE);
        let mut data = [0u32; 2];
        // SAFETY: fake source is never dereferenced by hardware.
        let transfer = unsafe {
            dma.read_peripheral(
                0x5000_0000usize as *const u32,
                &mut data,
                DmaRequest::new(90),
            )
        };
        assert_eq!(
            registers[0x40 / 4],
            2 | (2 << 16) | CTR1_DINC | CTR1_SAP_AHB
        );
        assert_eq!(registers[0x48 / 4], 8);
        core::mem::forget(transfer);
    }

    #[test]
    fn ring_copy_wraps() {
        let ring = [1u16, 2, 3, 4];
        let mut output = [0u16; 3];
        copy_from_ring(&ring, 3, &mut output);
        assert_eq!(output, [4, 1, 2]);
    }

    #[test]
    fn circular_transfer_programs_stable_self_link() {
        static STATE: DmaState = DmaState::new();
        let mut registers = [0u32; 128];
        registers[0x10 / 4] = CSR_IDLEF;
        let mut dma = channel(&mut registers, &STATE);
        let mut node = DmaNode::default();
        let mut data = [0u16; 4];
        // SAFETY: fake destination is not dereferenced.
        let mut ring = unsafe {
            dma.write_circular(
                &mut data,
                0x5000_0000usize as *mut u16,
                DmaRequest::new(84),
                &mut node,
            )
        };
        assert_eq!(ring.write_immediate(&[1, 2, 3, 4]), Ok((4, 0)));
        ring.start();
        assert_eq!(registers[0x48 / 4], 8);
        drop(ring);
        assert_eq!(node.br1, 8);
        assert_eq!(node.llr & !CLLR_LA_MASK, CLLR_LINEAR_UPDATES);
        assert_ne!(registers[0x7c / 4] & CLLR_LINEAR_UPDATES, 0);
    }

    #[test]
    fn circular_irq_counts_laps_without_masking_interrupts() {
        static STATE: DmaState = DmaState::new();
        let mut registers = [0u32; 128];
        let _dma = channel(&mut registers, &STATE);
        STATE.mode.store(MODE_CIRCULAR, Ordering::Release);
        registers[0x14 / 4] = CCR_IRQ_MASK | CCR_EN;
        registers[0x10 / 4] = CSR_TCF;
        STATE.on_interrupt();
        assert_eq!(STATE.complete_count.load(Ordering::Acquire), 1);
        assert_eq!(registers[0x14 / 4] & CCR_IRQ_MASK, CCR_IRQ_MASK);
    }

    #[test]
    fn one_shot_future_arms_only_completion_and_error_irqs() {
        use core::task::Waker;

        static STATE: DmaState = DmaState::new();
        let mut registers = [0u32; 128];
        registers[0x10 / 4] = CSR_IDLEF;
        let mut dma = channel(&mut registers, &STATE);
        let ch = dma.channel.ch;
        let mut dst = [0u8; 2];
        let mut transfer = dma.mem_to_mem(&[1u8, 2], &mut dst);
        let mut cx = Context::from_waker(Waker::noop());

        ch.CSR().write_value(CSR_HTF);
        STATE.on_interrupt();
        assert!(Pin::new(&mut transfer).poll(&mut cx).is_pending());
        assert_eq!(ch.CCR().read(), CCR_EN | CCR_ONESHOT_IRQS);

        ch.CSR().write_value(CSR_IDLEF | CSR_HTF | CSR_TCF);
        STATE.on_interrupt();
        assert_eq!(ch.CCR().read() & CCR_IRQ_MASK, 0);
        assert_eq!(Pin::new(&mut transfer).poll(&mut cx), Poll::Ready(Ok(())));
    }
    #[test]
    fn linked_list_loads_three_ranges_and_interrupts_on_the_last_node() {
        static STATE: DmaState = DmaState::new();
        let mut regs = [0u32; 128];
        let mut dma = channel(&mut regs, &STATE);
        let storage = Box::leak(Box::new([const { DmaNode::new() }; 3]));
        let mut builder = ScatterGatherBuilder::new(storage);
        let sources = [[1u16, 2], [3, 4], [5, 6]];
        let mut output = [0; 6];
        for (src, dst) in sources.iter().zip(output.chunks_exact_mut(2)) {
            builder.push(src, dst).unwrap();
        }
        dma.channel.options.priority = Some(Priority::VeryHigh);
        let base = 0x2006_1000;
        dma.channel
            .setup_list(&mut builder.nodes[..builder.len], base)
            .unwrap();
        let ch = dma.channel.ch;
        assert_eq!(ch.CLBAR().read(), 0x2006_0000);
        assert_eq!(ch.CTR2().read(), CTR2_SWREQ | CTR2_TCEM_LAST);
        assert_eq!(ch.CBR1().read(), 4);
        assert_eq!(ch.CLLR().read(), CLLR_LINEAR_UPDATES | 0x1018);
        assert_eq!(
            ch.CCR().read(),
            CCR_EN | CCR_ONESHOT_IRQS | (3 << CCR_PRIO_SHIFT)
        );
        assert_eq!(builder.nodes[1].llr, CLLR_LINEAR_UPDATES | 0x1030);
        assert_eq!(builder.nodes[2].llr, 0);
        assert_eq!(builder.nodes[2].dar, builder.nodes[0].dar + 8);
        assert_eq!(
            dma.channel
                .setup_list(&mut builder.nodes[..builder.len], 0x2006_FFE0),
            Err(ScatterGatherError::NodePlacement)
        );
    }

    #[test]
    fn lpdma_never_selects_hpdma_port_one() {
        static STATE: DmaState = DmaState::new();
        let mut regs = [0u32; 128];
        let mut dma = channel(&mut regs, &STATE);
        dma.channel.low_power = true;
        let data = [1u8, 2];
        // SAFETY: the peripheral address is written only to the fake registers.
        let transfer = unsafe {
            dma.write_peripheral(&data, 0x4600_0000usize as *mut u8, DmaRequest::new_lpdma(1))
        };
        assert_eq!(transfer.channel.ch.CTR1().read(), CTR1_SINC);
        assert_eq!(transfer.channel.ch.CTR2().read(), CTR2_DREQ | 1);
    }
}
