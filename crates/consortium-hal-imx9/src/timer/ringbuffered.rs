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

//! eDMA-backed TPM PWM and input-capture streams.
//!
//! The channel is named by type ([`Ch0`](super::Ch0)…[`Ch3`](super::Ch3)), so
//! the eDMA channel must implement [`Dma<T, C>`] for that TPM channel:
//!
//! ```ignore
//! let mut dma = DmaChannel::new(p.DMA3_CH23, Irqs); // TPM1 channels 0/2 on i.MX 93
//! let transfer = pwm.write_dma(Ch0, &mut dma, &values);
//! ```

use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll};

use crate::dma::{
    AnyDmaChannel, DmaChannel, DmaRequest, ReadableRingBuffer, RingError, Transfer,
    WritableRingBuffer,
};

use super::{Channel, Dma, Pwm, Timer, TimerChannel};
use crate::hal::mode::Async;

/// Input-capture edge selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum CaptureEdge {
    Rising,
    Falling,
    Both,
}

/// TPM input-capture mode over TPM `T`.
pub struct InputCapture<'d, T> {
    timer: Timer<'d, T>,
}

impl<'d, T> InputCapture<'d, T> {
    /// Configure a TPM for free-running input capture.
    pub fn new(timer: Timer<'d, T>) -> Self {
        let tpm = timer.regs();
        tpm.SC().modify(|w| w.set_CMOD(0));
        tpm.CNT().write(|w| w.set_COUNT(0));
        tpm.MOD().write(|w| w.set_MOD(u16::MAX as u32));
        tpm.SC().modify(|w| w.set_CMOD(1));
        Self { timer }
    }

    /// Configure a capture channel.
    pub fn configure_channel(&mut self, channel: Channel, edge: CaptureEdge) {
        let (elsa, elsb) = match edge {
            CaptureEdge::Rising => (true, false),
            CaptureEdge::Falling => (false, true),
            CaptureEdge::Both => (true, true),
        };
        self.timer
            .regs()
            .CONTROLS_CnSC(channel.index())
            .modify(|w| {
                w.set_MSA(false);
                w.set_MSB(false);
                w.set_ELSA(elsa);
                w.set_ELSB(elsb);
                w.set_CHF(true);
            });
    }

    /// Consume capture mode into an eDMA-backed channel.
    pub fn into_ring_buffered_channel<'a, C: TimerChannel, D: Dma<T, C>>(
        self,
        channel: C,
        dma: &'a mut DmaChannel<'_, D, Async>,
        buffer: &'a mut [u32],
    ) -> RingBufferedCapture<'a, 'd, T> {
        let _ = channel;
        RingBufferedCapture::new(self, C::CHANNEL, dma, D::REQUEST, buffer)
    }

    /// Perform a finite input-capture DMA transfer.
    pub fn read_dma<'a, C: TimerChannel, D: Dma<T, C>>(
        &'a mut self,
        channel: C,
        dma: &'a mut DmaChannel<'_, D, Async>,
        values: &'a mut [u32],
    ) -> CaptureTransfer<'a> {
        let _ = channel;
        let channel = C::CHANNEL;
        let dma_request = D::REQUEST;
        let register = self
            .timer
            .regs()
            .CONTROLS_CnV(channel.index())
            .as_ptr()
            .cast::<u32>();
        self.timer
            .regs()
            .CONTROLS_CnSC(channel.index())
            .modify(|w| {
                w.set_CHF(true);
                w.set_DMA(true);
            });
        // SAFETY: CnV is the TPM request's peripheral-to-memory data register.
        let transfer = unsafe { dma.read_peripheral_with_request(register, values, dma_request) };
        CaptureTransfer {
            transfer: Some(transfer),
            tpm: self.timer.regs(),
            channel,
        }
    }
}

impl<'d, T> Timer<'d, T> {
    /// Consume this timer into input-capture mode.
    pub fn into_input_capture(self) -> InputCapture<'d, T> {
        InputCapture::new(self)
    }
}

impl<'d, T> Pwm<'d, T> {
    /// Consume PWM mode into an eDMA-backed compare channel.
    ///
    /// ```compile_fail,E0597
    /// use consortium_hal_imx9::{Assigned, dma::DmaChannel, hal::mode::Async};
    /// use consortium_hal_imx9::timer::{Ch0, Dma, Instance, Timer};
    ///
    /// fn escape<T: Instance, D: Dma<T, Ch0>>(
    ///     mut timer: Assigned<'_, T>,
    ///     dma: &mut DmaChannel<'_, D, Async>,
    ///     buffer: &mut [u32],
    /// ) {
    ///     let stream = {
    ///         let mut local = timer.reborrow();
    ///         Timer::new(local.reborrow())
    ///             .into_pwm(1_000)
    ///             .into_ring_buffered_channel(Ch0, dma, buffer)
    ///     };
    ///     drop(stream);
    /// }
    /// ```
    pub fn into_ring_buffered_channel<'a, C: TimerChannel, D: Dma<T, C>>(
        self,
        channel: C,
        dma: &'a mut DmaChannel<'_, D, Async>,
        buffer: &'a mut [u32],
    ) -> RingBufferedPwm<'a, 'd, T> {
        let _ = channel;
        RingBufferedPwm::new(self, C::CHANNEL, dma, D::REQUEST, buffer)
    }

    /// Perform a finite sequence of compare-register writes.
    pub fn write_dma<'a, C: TimerChannel, D: Dma<T, C>>(
        &'a mut self,
        channel: C,
        dma: &'a mut DmaChannel<'_, D, Async>,
        values: &'a [u32],
    ) -> PwmTransfer<'a> {
        let _ = channel;
        let channel = C::CHANNEL;
        let dma_request = D::REQUEST;
        let register = self
            .timer
            .regs()
            .CONTROLS_CnV(channel.index())
            .as_ptr()
            .cast::<u32>();
        self.timer
            .regs()
            .CONTROLS_CnSC(channel.index())
            .modify(|w| w.set_DMA(true));
        // SAFETY: CnV is the TPM request's memory-to-peripheral data register.
        let transfer = unsafe { dma.write_peripheral_with_request(values, register, dma_request) };
        PwmTransfer {
            transfer: Some(transfer),
            tpm: self.timer.regs(),
            channel,
        }
    }
}

/// Finite PWM DMA transfer which disables the TPM request on cancellation.
pub struct PwmTransfer<'a> {
    transfer: Option<Transfer<'a, Async>>,
    tpm: crate::pac::peripherals::tpm::TPM,
    channel: Channel,
}

impl PwmTransfer<'_> {
    /// Busy-wait for completion.
    pub fn wait_blocking(mut self) -> Result<(), crate::dma::Error> {
        let result =
            consortium_core::log::unwrap!(self.transfer.take(), "transfer already consumed")
                .wait_blocking();
        self.disable_request();
        result
    }

    fn disable_request(&self) {
        self.tpm
            .CONTROLS_CnSC(self.channel.index())
            .modify(|w| w.set_DMA(false));
    }
}

impl Future for PwmTransfer<'_> {
    type Output = Result<(), crate::dma::Error>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let result = Pin::new(consortium_core::log::unwrap!(
            this.transfer.as_mut(),
            "transfer polled after completion"
        ))
        .poll(cx);
        if result.is_ready() {
            drop(this.transfer.take());
            this.disable_request();
        }
        result
    }
}

impl Drop for PwmTransfer<'_> {
    fn drop(&mut self) {
        drop(self.transfer.take());
        self.disable_request();
    }
}

/// Finite input-capture DMA transfer.
pub struct CaptureTransfer<'a> {
    transfer: Option<Transfer<'a, Async>>,
    tpm: crate::pac::peripherals::tpm::TPM,
    channel: Channel,
}

impl CaptureTransfer<'_> {
    /// Busy-wait for all timestamps.
    pub fn wait_blocking(mut self) -> Result<(), crate::dma::Error> {
        let result =
            consortium_core::log::unwrap!(self.transfer.take(), "transfer already consumed")
                .wait_blocking();
        self.disable_request();
        result
    }

    fn disable_request(&self) {
        self.tpm
            .CONTROLS_CnSC(self.channel.index())
            .modify(|w| w.set_DMA(false));
    }
}

impl Future for CaptureTransfer<'_> {
    type Output = Result<(), crate::dma::Error>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let result = Pin::new(consortium_core::log::unwrap!(
            this.transfer.as_mut(),
            "transfer polled after completion"
        ))
        .poll(cx);
        if result.is_ready() {
            drop(this.transfer.take());
            this.disable_request();
        }
        result
    }
}

impl Drop for CaptureTransfer<'_> {
    fn drop(&mut self) {
        drop(self.transfer.take());
        self.disable_request();
    }
}

/// Circular TPM compare stream.
pub struct RingBufferedPwm<'a, 'd, T> {
    pwm: Pwm<'d, T>,
    channel: Channel,
    ring: Option<WritableRingBuffer<'a, u32>>,
}

impl<'a, 'd, T> RingBufferedPwm<'a, 'd, T> {
    fn new(
        pwm: Pwm<'d, T>,
        channel: Channel,
        dma: &'a mut AnyDmaChannel<'_, Async>,
        dma_request: DmaRequest,
        buffer: &'a mut [u32],
    ) -> Self {
        let register = pwm
            .timer
            .regs()
            .CONTROLS_CnV(channel.index())
            .as_ptr()
            .cast::<u32>();
        // SAFETY: CnV is the TPM request's memory-to-peripheral data register.
        let ring = unsafe { dma.write_circular(buffer, register, dma_request) };
        Self {
            pwm,
            channel,
            ring: Some(ring),
        }
    }

    /// Prime unused slots.
    pub fn write_immediate(&mut self, input: &[u32]) -> Result<(usize, usize), RingError> {
        self.ring_mut().write_immediate(input)
    }

    /// Start compare updates.
    pub fn start(&mut self) {
        self.pwm
            .timer
            .regs()
            .CONTROLS_CnSC(self.channel.index())
            .modify(|w| w.set_DMA(true));
        self.ring_mut().start();
    }

    /// Queue compare values.
    pub fn write(&mut self, input: &[u32]) -> Result<(usize, usize), RingError> {
        self.ring_mut().write(input)
    }

    /// Queue all compare values asynchronously.
    pub async fn write_exact(&mut self, input: &[u32]) -> Result<usize, RingError> {
        self.ring_mut().write_exact(input).await
    }

    /// Pause DMA requests.
    pub fn pause(&mut self) {
        self.ring_mut().pause();
    }

    /// Resume DMA requests.
    pub fn resume(&mut self) {
        self.ring_mut().resume();
    }

    /// Stop DMA and disable the TPM request.
    pub async fn stop(&mut self) {
        self.ring_mut().stop().await;
        self.disable_request();
    }

    fn ring_mut(&mut self) -> &mut WritableRingBuffer<'a, u32> {
        consortium_core::log::unwrap!(self.ring.as_mut(), "ring has been released")
    }

    fn disable_request(&self) {
        self.pwm
            .timer
            .regs()
            .CONTROLS_CnSC(self.channel.index())
            .modify(|w| w.set_DMA(false));
    }
}

impl<T> Drop for RingBufferedPwm<'_, '_, T> {
    fn drop(&mut self) {
        drop(self.ring.take());
        self.disable_request();
    }
}

/// Circular TPM input-capture stream.
pub struct RingBufferedCapture<'a, 'd, T> {
    capture: InputCapture<'d, T>,
    channel: Channel,
    ring: Option<ReadableRingBuffer<'a, u32>>,
}

impl<'a, 'd, T> RingBufferedCapture<'a, 'd, T> {
    fn new(
        capture: InputCapture<'d, T>,
        channel: Channel,
        dma: &'a mut AnyDmaChannel<'_, Async>,
        dma_request: DmaRequest,
        buffer: &'a mut [u32],
    ) -> Self {
        let register = capture
            .timer
            .regs()
            .CONTROLS_CnV(channel.index())
            .as_ptr()
            .cast::<u32>();
        // SAFETY: CnV is the TPM request's peripheral-to-memory data register.
        let ring = unsafe { dma.read_circular(register, buffer, dma_request) };
        Self {
            capture,
            channel,
            ring: Some(ring),
        }
    }

    /// Start capture requests.
    pub fn start(&mut self) {
        self.capture
            .timer
            .regs()
            .CONTROLS_CnSC(self.channel.index())
            .modify(|w| {
                w.set_CHF(true);
                w.set_DMA(true);
            });
        self.ring_mut().start();
    }

    /// Read available capture timestamps.
    pub fn read(&mut self, output: &mut [u32]) -> Result<(usize, usize), RingError> {
        self.ring_mut().read(output)
    }

    /// Fill the complete output asynchronously.
    pub async fn read_exact(&mut self, output: &mut [u32]) -> Result<usize, RingError> {
        self.ring_mut().read_exact(output).await
    }

    /// Read only the newest timestamps.
    pub fn read_latest(&mut self, output: &mut [u32]) -> Result<usize, RingError> {
        self.ring_mut().read_latest(output)
    }

    /// Pause DMA requests.
    pub fn pause(&mut self) {
        self.ring_mut().pause();
    }

    /// Resume DMA requests.
    pub fn resume(&mut self) {
        self.ring_mut().resume();
    }

    /// Stop DMA and disable the TPM request.
    pub async fn stop(&mut self) {
        self.ring_mut().stop().await;
        self.disable_request();
    }

    fn ring_mut(&mut self) -> &mut ReadableRingBuffer<'a, u32> {
        consortium_core::log::unwrap!(self.ring.as_mut(), "ring has been released")
    }

    fn disable_request(&self) {
        self.capture
            .timer
            .regs()
            .CONTROLS_CnSC(self.channel.index())
            .modify(|w| w.set_DMA(false));
    }
}

impl<T> Drop for RingBufferedCapture<'_, '_, T> {
    fn drop(&mut self) {
        drop(self.ring.take());
        self.disable_request();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dma::DmaState;
    use crate::peripherals::TPM1;
    use crate::timer::{Ch0, Ch1, Ch2, Ch3, OverflowDma};

    #[cfg(feature = "mimx93")]
    const TPM_DMA_CHANNEL: usize = 23;
    #[cfg(any(feature = "mimx95", feature = "mimx952"))]
    const TPM_DMA_CHANNEL: usize = 26;

    #[cfg(feature = "mimx93")]
    type TpmDmaChannel = crate::peripherals::DMA3_CH23;
    #[cfg(any(feature = "mimx95", feature = "mimx952"))]
    type TpmDmaChannel = crate::peripherals::DMA3_CH26;
    #[cfg(feature = "mimx93")]
    type TpmOddDmaChannel = crate::peripherals::DMA3_CH24;
    #[cfg(any(feature = "mimx95", feature = "mimx952"))]
    type TpmOddDmaChannel = crate::peripherals::DMA3_CH27;

    #[test]
    fn finite_pwm_dma_enables_and_cleans_channel_request() {
        static STATE: DmaState = DmaState::new();
        let mut tpm_registers = [0u32; 0x40];
        let words = ((TPM_DMA_CHANNEL + 2) * 0x1_0000) / 4;
        let mut dma_registers = std::vec![0u32; words];

        // SAFETY: the fake TPM registers are word-aligned, cover every offset
        // the driver touches, and outlive the timer built over them.
        let tpm = unsafe {
            crate::pac::peripherals::tpm::TPM::from_ptr(tpm_registers.as_mut_ptr().cast())
        };
        let timer = Timer::<TPM1>::over(tpm, 24_000_000);
        let mut pwm = timer.into_pwm(20_000);
        let mut dma = DmaChannel::<TpmDmaChannel, Async>::assume(AnyDmaChannel::claim(
            crate::dma::DmaController::Dma3,
            dma_registers.as_mut_ptr().cast(),
            TPM_DMA_CHANNEL,
            &STATE,
        ));
        let values = [100u32, 200, 300];

        {
            let transfer = pwm.write_dma(Ch0, &mut dma, &values);
            assert_ne!(tpm_registers[0x20 / 4] & 1, 0);
            drop(transfer);
        }
        assert_eq!(tpm_registers[0x20 / 4] & 1, 0);
    }

    /// TPM1 is on eDMA3, where request `n` is channel `n`: channels 0/2 and
    /// 1/3 share a request each.
    #[test]
    fn tpm1_channel_pairs_share_a_request() {
        let even = <TpmDmaChannel as Dma<TPM1, Ch0>>::REQUEST;
        assert_eq!(even, <TpmDmaChannel as Dma<TPM1, Ch2>>::REQUEST);
        assert_eq!(usize::from(even.source()), TPM_DMA_CHANNEL);
        assert_eq!(even.controller(), crate::dma::DmaController::Dma3);
        let odd = <TpmOddDmaChannel as Dma<TPM1, Ch1>>::REQUEST;
        assert_eq!(odd, <TpmOddDmaChannel as Dma<TPM1, Ch3>>::REQUEST);
        assert_eq!(usize::from(odd.source()), TPM_DMA_CHANNEL + 1);
    }

    /// Later TPMs are on the secondary eDMA, so any of its channels serves them.
    #[test]
    fn later_tpm_instances_select_the_secondary_edma() {
        use crate::peripherals::TPM5;
        #[cfg(feature = "mimx93")]
        type Secondary = crate::peripherals::DMA4_CH0;
        #[cfg(any(feature = "mimx95", feature = "mimx952"))]
        type Secondary = crate::peripherals::EDMA5_2_CH0;
        let request = <Secondary as Dma<TPM5, Ch3>>::REQUEST;
        #[cfg(feature = "mimx93")]
        assert_eq!(request.controller(), crate::dma::DmaController::Dma4);
        #[cfg(any(feature = "mimx95", feature = "mimx952"))]
        assert_eq!(request.controller(), crate::dma::DmaController::Dma5);
        assert_eq!(request.source(), 32);
        assert_eq!(<Secondary as OverflowDma<TPM5>>::REQUEST.source(), 33);
    }
}
