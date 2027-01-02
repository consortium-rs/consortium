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

//! DMA-backed TIM waveform and capture streams.
//!
//! For a hardware smoke test, route one PWM pin to a capture pin, stream a
//! known compare pattern, and verify the captured edge intervals. Place the
//! buffers and [`DmaNode`] in DMA-coherent SRAM and forward the HPDMA channel
//! IRQ to [`crate::dma::InterruptHandler`].
//!
//! Compare and capture streams name their channel by type ([`Ch1`](super::Ch1)
//! …[`Ch4`](super::Ch4)), so the HPDMA channel must implement
//! [`Dma<T, C>`](super::Dma) for it; burst streams through `DMAR` need
//! [`UpDma<T>`](super::UpDma).

use crate::dma::{
    DmaChannel, DmaNode, DmaWord, Error as DmaError, ReadableRingBuffer, RingError,
    WritableRingBuffer,
};
use crate::hal::mode::{Async, Blocking};

use super::{
    Channel, ComplementaryPwm, Dma, InputCapture, Polarity, Pwm, Timer, TimerChannel, TimerWidth,
    UpDma,
};

mod sealed {
    pub trait Sealed {}
    impl Sealed for u16 {}
    impl Sealed for u32 {}
}

/// Counter-sized word accepted by TIM DMA.
pub trait TimerDmaWord: DmaWord + sealed::Sealed {}
impl TimerDmaWord for u16 {}
impl TimerDmaWord for u32 {}

fn validate_width<W: TimerDmaWord, T>(timer: &Timer<'_, T>) {
    let expected = match timer.width() {
        TimerWidth::Bits16 => 2,
        TimerWidth::Bits32 => 4,
    };
    assert_eq!(
        core::mem::size_of::<W>(),
        expected,
        "DMA word must match the timer counter width"
    );
}

fn compare_pointer<W, T>(timer: &Timer<'_, T>, channel: Channel) -> *mut W {
    timer.regs().CCR(channel.index()).as_ptr().cast()
}

struct ChannelDmaGuard<'a, 'd, T> {
    timer: &'a mut Timer<'d, T>,
    channel: Channel,
}

impl<T> Drop for ChannelDmaGuard<'_, '_, T> {
    fn drop(&mut self) {
        self.timer.set_capture_dma(self.channel, false);
    }
}

struct UpdateDmaGuard<'a, 'd, T>(&'a mut Timer<'d, T>);

impl<T> Drop for UpdateDmaGuard<'_, '_, T> {
    fn drop(&mut self) {
        self.0.set_update_dma(false);
    }
}

impl<'d, T> Pwm<'d, T> {
    /// Stream compare values continuously into one PWM channel.
    pub fn into_ring_buffered_channel<'a, W: TimerDmaWord, C: TimerChannel, D: Dma<T, C>>(
        self,
        channel: C,
        dma: &'a mut DmaChannel<'_, D, Async>,
        node: &'a mut DmaNode,
        buffer: &'a mut [W],
    ) -> RingBufferedPwmChannel<'a, 'd, T, W> {
        let _ = channel;
        let channel = C::CHANNEL;
        let (mut timer, max_duty) = self.into_parts();
        validate_width::<W, _>(&timer);
        timer.set_capture_dma(channel, false);
        let pointer = compare_pointer(&timer, channel);
        // SAFETY: CCR is a DMA-capable TIM register, and `D` serves this
        // timer/channel's request.
        let ring = unsafe { dma.write_circular(buffer, pointer, D::REQUEST, node) };
        RingBufferedPwmChannel {
            timer,
            ring,
            channel,
            max_duty: max_duty as u32 + 1,
            advanced: false,
        }
    }

    /// Send a finite compare sequence and wait asynchronously for completion.
    pub async fn write_dma<W: TimerDmaWord, C: TimerChannel, D: Dma<T, C>>(
        &mut self,
        channel: C,
        dma: &mut DmaChannel<'_, D, Async>,
        values: &[W],
    ) -> Result<(), DmaError> {
        let _ = channel;
        let channel = C::CHANNEL;
        validate_width::<W, _>(self.timer_mut());
        let pointer = compare_pointer(self.timer_mut(), channel);
        // SAFETY: CCR and the channel request `D` serves form a valid DMA sink.
        let transfer = unsafe { dma.write_peripheral(values, pointer, D::REQUEST) };
        self.timer_mut().set_capture_dma(channel, true);
        let _guard = ChannelDmaGuard {
            timer: self.timer_mut(),
            channel,
        };
        transfer.await
    }

    /// Send a finite compare sequence and busy-wait for completion.
    pub fn write_dma_blocking<W: TimerDmaWord, C: TimerChannel, D: Dma<T, C>, M>(
        &mut self,
        channel: C,
        dma: &mut DmaChannel<'_, D, M>,
        values: &[W],
    ) -> Result<(), DmaError> {
        let _ = channel;
        let channel = C::CHANNEL;
        validate_width::<W, _>(self.timer_mut());
        let pointer = compare_pointer(self.timer_mut(), channel);
        // SAFETY: CCR and the channel request `D` serves form a valid DMA sink.
        let transfer = unsafe { dma.write_peripheral(values, pointer, D::REQUEST) };
        self.timer_mut().set_capture_dma(channel, true);
        let _guard = ChannelDmaGuard {
            timer: self.timer_mut(),
            channel,
        };
        transfer.wait_blocking()
    }

    /// Send a finite TIM update-burst sequence through `DMAR`.
    pub async fn write_dma_burst<W: TimerDmaWord, D: UpDma<T>>(
        &mut self,
        dma: &mut DmaChannel<'_, D, Async>,
        base_register: u8,
        transfers_per_update: u8,
        values: &[W],
    ) -> Result<(), DmaError> {
        assert!(transfers_per_update > 0);
        assert_eq!(values.len() % transfers_per_update as usize, 0);
        validate_width::<W, _>(self.timer_mut());
        self.timer_mut()
            .configure_dma_burst(base_register, transfers_per_update);
        let pointer = self.timer_mut().regs().DMAR().as_ptr().cast();
        // SAFETY: DMAR is the TIM DMA-burst data port.
        let transfer = unsafe { dma.write_peripheral(values, pointer, D::REQUEST) };
        self.timer_mut().set_update_dma(true);
        let _guard = UpdateDmaGuard(self.timer_mut());
        transfer.await
    }

    /// Stream repeating multi-register frames through TIM `DMAR`.
    pub fn into_ring_buffered_burst<'a, W: TimerDmaWord, D: UpDma<T>>(
        self,
        dma: &'a mut DmaChannel<'_, D, Async>,
        node: &'a mut DmaNode,
        buffer: &'a mut [W],
        base_register: u8,
        transfers_per_update: u8,
    ) -> RingBufferedPwmBurst<'a, 'd, T, W> {
        assert!(transfers_per_update > 0);
        assert_eq!(buffer.len() % transfers_per_update as usize, 0);
        let (mut timer, _) = self.into_parts();
        validate_width::<W, _>(&timer);
        timer.configure_dma_burst(base_register, transfers_per_update);
        timer.set_update_dma(false);
        let pointer = timer.regs().DMAR().as_ptr().cast();
        // SAFETY: DMAR is the update-burst sink for `T`'s update request.
        let ring = unsafe { dma.write_circular(buffer, pointer, D::REQUEST, node) };
        RingBufferedPwmBurst {
            timer,
            ring,
            transfers_per_update,
        }
    }
}

impl<'d, T> ComplementaryPwm<'d, T> {
    /// Stream compare values continuously into an advanced PWM channel.
    pub fn into_ring_buffered_channel<'a, W: TimerDmaWord, C: TimerChannel, D: Dma<T, C>>(
        self,
        channel: C,
        dma: &'a mut DmaChannel<'_, D, Async>,
        node: &'a mut DmaNode,
        buffer: &'a mut [W],
    ) -> RingBufferedPwmChannel<'a, 'd, T, W> {
        let _ = channel;
        let channel = C::CHANNEL;
        let (mut timer, max_duty) = self.into_parts();
        validate_width::<W, _>(&timer);
        timer.set_capture_dma(channel, false);
        let pointer = compare_pointer(&timer, channel);
        // SAFETY: CCR is a DMA-capable advanced TIM register.
        let ring = unsafe { dma.write_circular(buffer, pointer, D::REQUEST, node) };
        RingBufferedPwmChannel {
            timer,
            ring,
            channel,
            max_duty: max_duty as u32 + 1,
            advanced: true,
        }
    }

    /// Send a finite compare sequence to an advanced timer channel.
    pub async fn write_dma<W: TimerDmaWord, C: TimerChannel, D: Dma<T, C>>(
        &mut self,
        channel: C,
        dma: &mut DmaChannel<'_, D, Async>,
        values: &[W],
    ) -> Result<(), DmaError> {
        let _ = channel;
        let channel = C::CHANNEL;
        validate_width::<W, _>(self.timer_mut());
        let pointer = compare_pointer(self.timer_mut(), channel);
        // SAFETY: CCR is the DMA sink for this advanced TIM channel.
        let transfer = unsafe { dma.write_peripheral(values, pointer, D::REQUEST) };
        self.timer_mut().set_capture_dma(channel, true);
        let _guard = ChannelDmaGuard {
            timer: self.timer_mut(),
            channel,
        };
        transfer.await
    }

    /// Busy-waiting form of [`ComplementaryPwm::write_dma`].
    pub fn write_dma_blocking<W: TimerDmaWord, C: TimerChannel, D: Dma<T, C>, M>(
        &mut self,
        channel: C,
        dma: &mut DmaChannel<'_, D, M>,
        values: &[W],
    ) -> Result<(), DmaError> {
        let _ = channel;
        let channel = C::CHANNEL;
        validate_width::<W, _>(self.timer_mut());
        let pointer = compare_pointer(self.timer_mut(), channel);
        // SAFETY: CCR is the DMA sink for this advanced TIM channel.
        let transfer = unsafe { dma.write_peripheral(values, pointer, D::REQUEST) };
        self.timer_mut().set_capture_dma(channel, true);
        let _guard = ChannelDmaGuard {
            timer: self.timer_mut(),
            channel,
        };
        transfer.wait_blocking()
    }

    /// Send a finite advanced-TIM update-burst sequence.
    pub async fn write_dma_burst<W: TimerDmaWord, D: UpDma<T>>(
        &mut self,
        dma: &mut DmaChannel<'_, D, Async>,
        base_register: u8,
        transfers_per_update: u8,
        values: &[W],
    ) -> Result<(), DmaError> {
        assert!(transfers_per_update > 0);
        assert_eq!(values.len() % transfers_per_update as usize, 0);
        validate_width::<W, _>(self.timer_mut());
        self.timer_mut()
            .configure_dma_burst(base_register, transfers_per_update);
        let pointer = self.timer_mut().regs().DMAR().as_ptr().cast();
        // SAFETY: DMAR is the advanced TIM update-burst port.
        let transfer = unsafe { dma.write_peripheral(values, pointer, D::REQUEST) };
        self.timer_mut().set_update_dma(true);
        let _guard = UpdateDmaGuard(self.timer_mut());
        transfer.await
    }
}

/// DMA-driven PWM channel.
pub struct RingBufferedPwmChannel<'a, 'd, T, W: TimerDmaWord> {
    timer: Timer<'d, T>,
    ring: WritableRingBuffer<'a, W>,
    channel: Channel,
    max_duty: u32,
    advanced: bool,
}

impl<T, W: TimerDmaWord> RingBufferedPwmChannel<'_, '_, T, W> {
    pub fn write_immediate(&mut self, values: &[W]) -> Result<(usize, usize), RingError> {
        self.ring.write_immediate(values)
    }

    pub fn start(&mut self) {
        self.ring.start();
        self.timer.set_capture_dma(self.channel, true);
        self.timer.set_channel_enabled(self.channel, true);
        if self.advanced {
            self.timer.set_main_output(true);
        }
    }

    pub fn write(&mut self, values: &[W]) -> Result<(usize, usize), RingError> {
        self.ring.write(values)
    }

    pub async fn write_exact(&mut self, values: &[W]) -> Result<usize, RingError> {
        self.ring.write_exact(values).await
    }

    pub fn set_polarity(&mut self, polarity: Polarity) {
        self.timer.set_channel_polarity(self.channel, polarity);
    }

    pub const fn max_duty_cycle(&self) -> u32 {
        self.max_duty
    }

    pub const fn capacity(&self) -> usize {
        self.ring.capacity()
    }

    pub fn pause(&mut self) {
        self.ring.pause();
    }

    pub fn resume(&mut self) {
        self.ring.resume();
    }

    pub async fn stop(&mut self) {
        self.ring.stop().await;
        self.timer.set_channel_enabled(self.channel, false);
        self.timer.set_capture_dma(self.channel, false);
    }
}

impl<T, W: TimerDmaWord> Drop for RingBufferedPwmChannel<'_, '_, T, W> {
    fn drop(&mut self) {
        self.timer.set_channel_enabled(self.channel, false);
        self.timer.set_capture_dma(self.channel, false);
        if self.advanced {
            self.timer.set_main_output(false);
        }
    }
}

/// Circular TIM update-burst stream for synchronized register frames.
pub struct RingBufferedPwmBurst<'a, 'd, T, W: TimerDmaWord> {
    timer: Timer<'d, T>,
    ring: WritableRingBuffer<'a, W>,
    transfers_per_update: u8,
}

impl<T, W: TimerDmaWord> RingBufferedPwmBurst<'_, '_, T, W> {
    pub fn write_immediate(&mut self, frames: &[W]) -> Result<(usize, usize), RingError> {
        assert_eq!(frames.len() % self.transfers_per_update as usize, 0);
        self.ring.write_immediate(frames)
    }

    pub fn start(&mut self) {
        self.ring.start();
        self.timer.set_update_dma(true);
    }

    pub fn write(&mut self, frames: &[W]) -> Result<(usize, usize), RingError> {
        assert_eq!(frames.len() % self.transfers_per_update as usize, 0);
        self.ring.write(frames)
    }

    pub async fn write_exact(&mut self, frames: &[W]) -> Result<usize, RingError> {
        assert_eq!(frames.len() % self.transfers_per_update as usize, 0);
        self.ring.write_exact(frames).await
    }

    pub const fn transfers_per_update(&self) -> u8 {
        self.transfers_per_update
    }

    pub async fn stop(&mut self) {
        self.ring.stop().await;
        self.timer.set_update_dma(false);
    }
}

impl<T, W: TimerDmaWord> Drop for RingBufferedPwmBurst<'_, '_, T, W> {
    fn drop(&mut self) {
        self.timer.set_update_dma(false);
    }
}

impl<'d, T> InputCapture<'d, T, Blocking> {
    /// Capture one finite sequence of edge timestamps using DMA.
    pub async fn read_dma<W: TimerDmaWord, C: TimerChannel, D: Dma<T, C>>(
        &mut self,
        channel: C,
        dma: &mut DmaChannel<'_, D, Async>,
        values: &mut [W],
    ) -> Result<(), DmaError> {
        let _ = channel;
        let channel = C::CHANNEL;
        validate_width::<W, _>(self.timer_mut());
        self.timer_mut().set_capture_dma(channel, true);
        let pointer = compare_pointer(self.timer_mut(), channel);
        let _guard = ChannelDmaGuard {
            timer: self.timer_mut(),
            channel,
        };
        // SAFETY: CCR is the source for this TIM channel's capture request.
        unsafe { dma.read_peripheral(pointer, values, D::REQUEST) }.await
    }

    /// Continuously capture timestamps from one channel.
    pub fn into_ring_buffered_channel<'a, W: TimerDmaWord, C: TimerChannel, D: Dma<T, C>>(
        self,
        channel: C,
        dma: &'a mut DmaChannel<'_, D, Async>,
        node: &'a mut DmaNode,
        buffer: &'a mut [W],
    ) -> RingBufferedCapture<'a, 'd, T, W> {
        let _ = channel;
        let channel = C::CHANNEL;
        let mut timer = self.into_timer();
        validate_width::<W, _>(&timer);
        timer.set_capture_dma(channel, false);
        let pointer = compare_pointer(&timer, channel);
        // SAFETY: CCR is the capture source for the request `D` serves.
        let ring = unsafe { dma.read_circular(pointer, buffer, D::REQUEST, node) };
        RingBufferedCapture {
            timer,
            ring,
            channel,
        }
    }
}

/// DMA-backed input-capture stream.
pub struct RingBufferedCapture<'a, 'd, T, W: TimerDmaWord> {
    timer: Timer<'d, T>,
    ring: ReadableRingBuffer<'a, W>,
    channel: Channel,
}

impl<T, W: TimerDmaWord> RingBufferedCapture<'_, '_, T, W> {
    pub fn start(&mut self) {
        self.ring.start();
        self.timer.set_capture_dma(self.channel, true);
        self.timer.set_channel_enabled(self.channel, true);
        self.timer.start();
    }

    pub fn read(&mut self, values: &mut [W]) -> Result<(usize, usize), RingError> {
        self.ring.read(values)
    }

    pub async fn read_exact(&mut self, values: &mut [W]) -> Result<usize, RingError> {
        self.ring.read_exact(values).await
    }

    pub fn read_latest(&mut self, values: &mut [W]) -> Result<usize, RingError> {
        self.ring.read_latest(values)
    }

    pub const fn capacity(&self) -> usize {
        self.ring.capacity()
    }

    pub async fn stop(&mut self) {
        self.ring.stop().await;
        self.timer.stop();
        self.timer.set_capture_dma(self.channel, false);
    }
}

impl<T, W: TimerDmaWord> Drop for RingBufferedCapture<'_, '_, T, W> {
    fn drop(&mut self) {
        self.timer.stop();
        self.timer.set_capture_dma(self.channel, false);
    }
}

#[cfg(test)]
mod tests {
    use super::{Channel, Timer, TimerWidth, compare_pointer, validate_width};
    use crate::pac::peripherals::timer::TIM;

    #[test]
    fn compare_pointer_selects_ccr_channel() {
        let mut registers = [0u32; 256];
        // SAFETY: the fake MMIO array remains alive and exclusively owned.
        let timer = unsafe {
            Timer::<crate::peripherals::TIM3>::over(
                TIM::from_ptr(registers.as_mut_ptr().cast()),
                200_000_000,
                TimerWidth::Bits16,
            )
        };
        let offset = compare_pointer::<u16, _>(&timer, Channel::Ch4) as usize
            - registers.as_mut_ptr() as usize;
        assert_eq!(offset, 0x40);
        validate_width::<u16, _>(&timer);
    }

    #[test]
    #[should_panic]
    fn rejects_dma_word_different_from_timer_width() {
        let mut registers = [0u32; 256];
        // SAFETY: the fake MMIO array remains alive and exclusively owned.
        let timer = unsafe {
            Timer::<crate::peripherals::TIM3>::over(
                TIM::from_ptr(registers.as_mut_ptr().cast()),
                200_000_000,
                TimerWidth::Bits16,
            )
        };
        validate_width::<u32, _>(&timer);
    }
}
