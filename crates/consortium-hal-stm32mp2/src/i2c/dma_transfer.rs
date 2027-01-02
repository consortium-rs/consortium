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

//! Asynchronous controller DMA data phases.

use core::future::Future;
use core::pin::Pin;

use super::{
    Address, Error, Event, I2c, Instance, MAX_NBYTES, RecoverGuard, RxDma, TxDma, check_error,
};
use crate::dma::{DmaChannel, Transfer};
use crate::mode::Async;
use embedded_hal::i2c::Operation;

const DMA_THRESHOLD: usize = 16;

impl<T: Instance> I2c<'_, T, Async> {
    /// Write bytes to a seven- or ten-bit address and issue STOP.
    ///
    /// # Safety
    /// The buffer must be DMA-reachable and coherent. Await or drop the
    /// future before reusing the DMA buffers. Never leak a pending future.
    pub async unsafe fn write_dma_async<D: TxDma<T>>(
        &mut self,
        address: Address,
        bytes: &[u8],
        tx: &mut DmaChannel<'_, D, Async>,
    ) -> Result<(), Error> {
        if bytes.len() < DMA_THRESHOLD {
            return self
                .transaction_async(address, &mut [Operation::Write(bytes)])
                .await;
        }
        if !address.is_valid() {
            return Err(Error::InvalidAddress);
        }
        let guard = RecoverGuard::new(self.regs);
        self.begin_segment_async(false).await?;
        // SAFETY: The caller provides suitable DMA memory and owns the future.
        unsafe { self.dma_write::<D>(address, false, bytes, tx).await? };
        self.finish_async().await?;
        guard.defuse();
        Ok(())
    }

    /// Read bytes from a seven- or ten-bit address and issue STOP.
    ///
    /// # Safety
    /// The buffer must be DMA-reachable and coherent. Await or drop the
    /// future before reusing the DMA buffers. Never leak a pending future.
    pub async unsafe fn read_dma_async<D: RxDma<T>>(
        &mut self,
        address: Address,
        bytes: &mut [u8],
        rx: &mut DmaChannel<'_, D, Async>,
    ) -> Result<(), Error> {
        if bytes.len() < DMA_THRESHOLD {
            return self
                .transaction_async(address, &mut [Operation::Read(bytes)])
                .await;
        }
        if !address.is_valid() {
            return Err(Error::InvalidAddress);
        }
        let guard = RecoverGuard::new(self.regs);
        self.begin_segment_async(false).await?;
        // SAFETY: The caller provides suitable DMA memory and owns the future.
        unsafe { self.dma_read::<D>(address, false, bytes, rx).await? };
        self.finish_async().await?;
        guard.defuse();
        Ok(())
    }

    /// Write, issue a repeated START, read, and issue STOP. Short phases use
    /// interrupts since the setup cost would dominate the DMA transfer.
    ///
    /// # Safety
    /// The buffers must be DMA-reachable and coherent. Await or drop the
    /// future before reusing the DMA buffers. Never leak a pending future.
    pub async unsafe fn write_read_dma_async<TX: TxDma<T>, RX: RxDma<T>>(
        &mut self,
        address: Address,
        write: &[u8],
        read: &mut [u8],
        tx: &mut DmaChannel<'_, TX, Async>,
        rx: &mut DmaChannel<'_, RX, Async>,
    ) -> Result<(), Error> {
        if write.len().max(read.len()) < DMA_THRESHOLD {
            return self
                .transaction_async(
                    address,
                    &mut [Operation::Write(write), Operation::Read(read)],
                )
                .await;
        }
        if !address.is_valid() {
            return Err(Error::InvalidAddress);
        }
        let guard = RecoverGuard::new(self.regs);
        self.begin_segment_async(false).await?;
        // SAFETY: The caller provides suitable DMA memory and owns the future.
        unsafe {
            self.dma_write::<TX>(address, false, write, tx).await?;
        }
        // SAFETY: The caller provides suitable DMA memory and owns the future.
        unsafe {
            self.dma_read::<RX>(address, true, read, rx).await?;
        }
        self.finish_async().await?;
        guard.defuse();
        Ok(())
    }

    async unsafe fn dma_write<D: TxDma<T>>(
        &self,
        address: Address,
        restart: bool,
        bytes: &[u8],
        tx: &mut DmaChannel<'_, D, Async>,
    ) -> Result<(), Error> {
        let mut remaining = bytes.len();
        if restart {
            self.begin_segment_async(true).await?;
        }
        self.setup(
            address,
            false,
            remaining.min(MAX_NBYTES) as u8,
            remaining > MAX_NBYTES,
            restart,
        );
        if bytes.len() < DMA_THRESHOLD {
            for &byte in bytes {
                self.wait_async(Event::Tx).await?;
                self.regs.TXDR().write(|w| w.set_TXDATA(byte));
            }
            return Ok(());
        }
        for chunk in bytes.chunks(MAX_NBYTES) {
            // SAFETY: The typed request serves this register.
            let mut transfer =
                unsafe { tx.write_peripheral(chunk, self.regs.TXDR().as_ptr().cast(), D::REQUEST) };
            self.regs.CR1().modify(|w| w.set_TXDMAEN(true));
            self.wait_dma_async(&mut transfer).await?;
            self.regs.CR1().modify(|w| w.set_TXDMAEN(false));
            drop(transfer);
            remaining -= chunk.len();
            if remaining != 0 {
                self.reload_async(remaining).await?;
            }
        }
        Ok(())
    }

    async unsafe fn dma_read<D: RxDma<T>>(
        &self,
        address: Address,
        restart: bool,
        bytes: &mut [u8],
        rx: &mut DmaChannel<'_, D, Async>,
    ) -> Result<(), Error> {
        let mut remaining = bytes.len();
        if restart {
            self.begin_segment_async(true).await?;
        }
        self.setup(
            address,
            true,
            remaining.min(MAX_NBYTES) as u8,
            remaining > MAX_NBYTES,
            restart,
        );
        if bytes.len() < DMA_THRESHOLD {
            for slot in bytes {
                *slot = {
                    self.wait_async(Event::Rx).await?;
                    self.regs.RXDR().read().RXDATA()
                };
            }
            return Ok(());
        }
        for chunk in bytes.chunks_mut(MAX_NBYTES) {
            // SAFETY: The typed request serves this register.
            let mut transfer =
                unsafe { rx.read_peripheral(self.regs.RXDR().as_ptr().cast(), chunk, D::REQUEST) };
            self.regs.CR1().modify(|w| w.set_RXDMAEN(true));
            self.wait_dma_async(&mut transfer).await?;
            self.regs.CR1().modify(|w| w.set_RXDMAEN(false));
            drop(transfer);
            remaining -= chunk.len();
            if remaining != 0 {
                self.reload_async(remaining).await?;
            }
        }
        Ok(())
    }

    async fn wait_dma_async(&self, transfer: &mut Transfer<'_, Async>) -> Result<(), Error> {
        core::future::poll_fn(|cx| {
            self.state.waker.register(cx.waker());
            critical_section::with(|_| {
                self.regs.CR1().modify(|w| {
                    w.set_NACKIE(true);
                    w.set_ERRIE(true);
                    w.set_STOPIE(true);
                });
            });
            check_error(self.regs.ISR().read(), false)?;
            Pin::new(&mut *transfer).poll(cx).map_err(Error::Dma)
        })
        .await
    }
}
