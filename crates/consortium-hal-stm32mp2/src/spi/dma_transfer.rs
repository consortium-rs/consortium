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

//! Typed, one-shot SPI controller and target DMA transfers.

use core::future::{Future, poll_fn};
use core::pin::Pin;
use core::task::Poll;

use super::{
    AbortGuard, Binding, Config, ConfigError, Error, Instance, InterruptHandler, InterruptSignal,
    Peri, RxDma, Spi, TxDma, Word, signal,
};
use crate::dma::{DmaChannel, Transfer};
use crate::mode::Async;

impl<W: Word> Spi<'_, Async, W> {
    /// Exchange equal-length buffers using the instance's transmit and receive
    /// requests. The word type determines the frame width.
    ///
    /// # Safety
    /// Both buffers must be DMA-reachable and coherent. Await or drop the
    /// future before reusing them. Never leak a pending DMA future.
    pub async unsafe fn transfer_dma<T: Instance, TX: TxDma<T>, RX: RxDma<T>>(
        &mut self,
        tx: &mut DmaChannel<'_, TX, Async>,
        rx: &mut DmaChannel<'_, RX, Async>,
        read: &mut [W],
        write: &[W],
    ) -> Result<(), Error> {
        // SAFETY: The caller supplies suitable buffers and owns the future.
        unsafe {
            self.exchange_dma::<T, TX, RX>(tx, rx, read, write, false)
                .await
        }
    }

    /// Transmit using DMA with the receive path masked.
    ///
    /// # Safety
    /// The input must be DMA-reachable and coherent. Await or drop the future
    /// before reusing it. Never leak a pending DMA future.
    pub async unsafe fn write_dma<T: Instance, D: TxDma<T>>(
        &mut self,
        tx: &mut DmaChannel<'_, D, Async>,
        write: &[W],
    ) -> Result<(), Error> {
        self.check_dma::<T>(write.len())?;
        if write.is_empty() {
            return Ok(());
        }
        self.wiring.directions(false, true)?;
        if self.regs.CFG1().read().CRCEN() {
            return Err(Error::Direction);
        }
        let guard = AbortGuard::new(self.regs);
        self.setup_dma(write.len(), true, false);
        // SAFETY: The instance and request type select this FIFO register.
        let mut transfer = unsafe { tx.write_peripheral(write, self.txdr(), D::REQUEST) };
        self.start_dma(true, false, false);
        self.wait_dma(Some(&mut transfer), None).await?;
        self.finish_dma().await?;
        guard.defuse();
        Ok(())
    }

    /// Receive using DMA. The controller clocks the receive frames with its
    /// transmit path masked.
    ///
    /// # Safety
    /// The destination must be DMA-reachable and coherent. Await or drop the
    /// future before reusing it. Never leak a pending DMA future.
    pub async unsafe fn read_dma<T: Instance, D: RxDma<T>>(
        &mut self,
        rx: &mut DmaChannel<'_, D, Async>,
        read: &mut [W],
    ) -> Result<(), Error> {
        self.check_dma::<T>(read.len())?;
        if read.is_empty() {
            return Ok(());
        }
        let len = read.len();
        self.wiring.directions(true, false)?;
        if self.regs.CFG1().read().CRCEN() {
            return Err(Error::Direction);
        }
        let guard = AbortGuard::new(self.regs);
        self.setup_dma(len, false, true);
        // SAFETY: The instance and request type select this FIFO register.
        let mut transfer = unsafe { rx.read_peripheral(self.rxdr(), read, D::REQUEST) };
        self.start_dma(false, true, false);
        self.wait_dma(None, Some(&mut transfer)).await?;
        self.finish_dma().await?;
        guard.defuse();
        Ok(())
    }

    async unsafe fn exchange_dma<T: Instance, TX: TxDma<T>, RX: RxDma<T>>(
        &mut self,
        tx: &mut DmaChannel<'_, TX, Async>,
        rx: &mut DmaChannel<'_, RX, Async>,
        read: &mut [W],
        write: &[W],
        target: bool,
    ) -> Result<(), Error> {
        self.check_dma::<T>(write.len())?;
        if read.len() != write.len() {
            return Err(Error::InvalidDma);
        }
        if write.is_empty() {
            return Ok(());
        }
        self.wiring.directions(true, true)?;
        let guard = AbortGuard::new(self.regs);
        self.setup_dma(write.len(), true, true);
        // SAFETY: The instance and request types select these FIFO registers.
        let mut input = unsafe { rx.read_peripheral(self.rxdr(), read, RX::REQUEST) };
        // SAFETY: The instance and request types select these FIFO registers.
        let mut output = unsafe { tx.write_peripheral(write, self.txdr(), TX::REQUEST) };
        self.start_dma(true, true, target);
        self.wait_dma(Some(&mut output), Some(&mut input)).await?;
        self.finish_dma().await?;
        guard.defuse();
        Ok(())
    }

    fn check_dma<T: Instance>(&self, len: usize) -> Result<(), Error> {
        if self.regs.as_ptr() != T::regs().as_ptr()
            || len > crate::dma::MAX_TRANSFER / core::mem::size_of::<W>()
            || len > self.device_words
        {
            return Err(Error::InvalidDma);
        }
        Ok(())
    }

    async fn wait_dma<'a>(
        &self,
        mut tx: Option<&mut Transfer<'a, Async>>,
        mut rx: Option<&mut Transfer<'a, Async>>,
    ) -> Result<(), Error> {
        poll_fn(|cx| {
            self.state.waker.register(cx.waker());
            critical_section::with(|_| Self::arm_errors(&self.regs));
            self.check_error()?;
            for transfer in [&mut tx, &mut rx] {
                if let Some(channel) = transfer.as_deref_mut()
                    && let Poll::Ready(result) = Pin::new(channel).poll(cx)
                {
                    result.map_err(Error::Dma)?;
                    *transfer = None;
                }
            }
            if tx.is_none() && rx.is_none() {
                Poll::Ready(Ok(()))
            } else {
                Poll::Pending
            }
        })
        .await
    }

    fn setup_dma(&self, len: usize, tx: bool, rx: bool) {
        self.set_direction(tx, rx);
        self.regs.CR2().modify(|w| w.set_TSIZE(len as u16));
    }

    fn start_dma(&self, tx: bool, rx: bool, target: bool) {
        self.regs.CFG1().modify(|w| {
            w.set_TXDMAEN(tx);
            w.set_RXDMAEN(rx);
        });
        self.regs.CR1().modify(|w| w.set_SPE(true));
        if !target {
            self.regs.CR1().modify(|w| w.set_CSTART(true));
        }
    }

    async fn finish_dma(&self) -> Result<(), Error> {
        self.wait_eot().await?;
        self.finish();
        self.regs.CFG1().modify(|w| {
            w.set_TXDMAEN(false);
            w.set_RXDMAEN(false);
        });
        self.regs.CFG2().modify(|w| w.set_COMM(0));
        Ok(())
    }
}

/// SPI target with external clock and hardware chip select. Arm its DMA
/// transfer before the controller asserts chip select.
pub struct SpiTarget<'d, W: Word = u8> {
    spi: Spi<'d, Async, W>,
}

impl<'d, W: Word> SpiTarget<'d, W> {
    /// Initialize a platform-assigned SPI target. Route SCK and the hardware
    /// chip-select input in the platform assignment.
    pub fn new<T: Instance + InterruptSignal<signal::irq> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        config: Config,
    ) -> Result<Self, ConfigError> {
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        let (peri, _) = peri.into_assigned().into_parts();
        // SAFETY: The assignment proves the platform owns and routes this instance.
        unsafe { Self::new_raw(peri, irqs, T::frequency(), config) }
    }

    /// Initialize a target with externally supplied SCK and chip select.
    ///
    /// # Safety
    /// The platform must grant the instance and configure its clock, data and
    /// hardware chip-select pins for target operation.
    pub unsafe fn new_raw<T: Instance + InterruptSignal<signal::irq>>(
        peri: Peri<'d, T>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        clock_hz: u32,
        config: Config,
    ) -> Result<Self, ConfigError> {
        // SAFETY: The caller supplies the platform configuration and binding.
        let spi = unsafe { Spi::new_word_raw(peri, irqs, clock_hz, config)? };
        spi.regs.CFG2().modify(|w| {
            w.set_MASTER(false);
            w.set_SSM(false);
            w.set_SSOE(false);
            w.set_SSOM(false);
        });
        Ok(Self { spi })
    }

    /// Exchange one complete controller transaction of the given frame count.
    ///
    /// # Safety
    /// Both buffers must be DMA-reachable and coherent. Await or drop the
    /// future before reusing them. Never leak a pending DMA future.
    pub async unsafe fn transfer_dma<T: Instance, TX: TxDma<T>, RX: RxDma<T>>(
        &mut self,
        tx: &mut DmaChannel<'_, TX, Async>,
        rx: &mut DmaChannel<'_, RX, Async>,
        read: &mut [W],
        write: &[W],
    ) -> Result<(), Error> {
        // SAFETY: The caller supplies suitable buffers and owns the future.
        unsafe {
            self.spi
                .exchange_dma::<T, TX, RX>(tx, rx, read, write, true)
                .await
        }
    }
}
