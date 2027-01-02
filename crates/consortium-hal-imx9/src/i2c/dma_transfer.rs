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
    Address, Error, I2c, Instance, MAX_RX_RUN, RecoverGuard, RxDma, TxDma, address_commands, cmd,
};
use crate::dma::{DmaChannel, Transfer};
use crate::mode::Async;
use embedded_hal::i2c::Operation;

const DMA_THRESHOLD: usize = 16;

impl I2c<'_, Async> {
    /// Write bytes to a seven- or ten-bit address and issue STOP.
    ///
    /// # Safety
    /// The buffer must be DMA-reachable and coherent. Await or drop the
    /// future before reusing the DMA buffers. Never leak a pending future.
    pub async unsafe fn write_dma<T: Instance, D: TxDma<T>>(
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
        if self.regs != T::regs() {
            return Err(Error::InvalidDma);
        }
        let guard = RecoverGuard::new(self.regs);
        self.clear_status();
        // SAFETY: The caller provides suitable DMA memory and owns the future.
        unsafe { self.dma_write::<T, D>(address, false, bytes, tx).await? };
        self.stop_async().await?;
        guard.defuse();
        Ok(())
    }

    /// Read bytes from a seven- or ten-bit address and issue STOP.
    ///
    /// # Safety
    /// The buffer must be DMA-reachable and coherent. Await or drop the
    /// future before reusing the DMA buffers. Never leak a pending future.
    pub async unsafe fn read_dma<T: Instance, D: RxDma<T>>(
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
        if self.regs != T::regs() {
            return Err(Error::InvalidDma);
        }
        let guard = RecoverGuard::new(self.regs);
        self.clear_status();
        // SAFETY: The caller provides suitable DMA memory and owns the future.
        unsafe { self.dma_read::<T, D>(address, false, bytes, rx).await? };
        self.stop_async().await?;
        guard.defuse();
        Ok(())
    }

    /// Write, issue a repeated START, read, and issue STOP. Short phases use
    /// interrupts since the setup cost would dominate the DMA transfer.
    ///
    /// # Safety
    /// The buffers must be DMA-reachable and coherent. Await or drop the
    /// future before reusing the DMA buffers. Never leak a pending future.
    pub async unsafe fn write_read_dma<T: Instance, TX: TxDma<T>, RX: RxDma<T>>(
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
        if read.is_empty() {
            return Err(Error::ZeroLengthTransfer);
        }
        if !address.is_valid() {
            return Err(Error::InvalidAddress);
        }
        if self.regs != T::regs() {
            return Err(Error::InvalidDma);
        }
        let guard = RecoverGuard::new(self.regs);
        self.clear_status();
        // SAFETY: The caller provides suitable DMA memory and owns the future.
        unsafe {
            self.dma_write::<T, TX>(address, false, write, tx).await?;
        }
        // SAFETY: The caller provides suitable DMA memory and owns the future.
        unsafe {
            self.dma_read::<T, RX>(address, true, read, rx).await?;
        }
        self.stop_async().await?;
        guard.defuse();
        Ok(())
    }

    async unsafe fn dma_write<T: Instance, D: TxDma<T>>(
        &self,
        address: Address,
        restart: bool,
        bytes: &[u8],
        tx: &mut DmaChannel<'_, D, Async>,
    ) -> Result<(), Error> {
        self.dma_address(address, false, restart).await?;
        if bytes.len() < DMA_THRESHOLD {
            for &byte in bytes {
                self.wait_tx_ready_async().await?;
                self.push(cmd::TRANSMIT, byte);
            }
            return Ok(());
        }
        for chunk in bytes.chunks(crate::dma::MAX_PERIPHERAL_TRANSFER) {
            // SAFETY: The instance check and typed request select MTDR.
            let mut transfer = unsafe {
                tx.write_peripheral_with_request(
                    chunk,
                    self.regs.MTDR().as_ptr().cast(),
                    D::REQUEST,
                )
            };
            self.regs.MDER().write(|w| w.set_TDDE(true));
            self.wait_dma_async(&mut transfer).await?;
            self.regs.MDER().write(|_| {});
        }
        Ok(())
    }

    async unsafe fn dma_read<T: Instance, D: RxDma<T>>(
        &self,
        address: Address,
        restart: bool,
        bytes: &mut [u8],
        rx: &mut DmaChannel<'_, D, Async>,
    ) -> Result<(), Error> {
        self.dma_address(address, true, restart).await?;
        if bytes.len() < DMA_THRESHOLD {
            self.wait_tx_ready_async().await?;
            self.push(cmd::RECEIVE, (bytes.len() - 1) as u8);
            for slot in bytes {
                *slot = self.wait_rx_async().await?;
            }
            return Ok(());
        }
        self.wait_tx_ready_async().await?;
        self.push(cmd::RECEIVE, (bytes.len().min(MAX_RX_RUN) - 1) as u8);
        let mut chunks = bytes.chunks_mut(MAX_RX_RUN).peekable();
        while let Some(chunk) = chunks.next() {
            // SAFETY: The instance check and typed request select MRDR.
            let mut transfer = unsafe {
                rx.read_peripheral_with_request(self.regs.MRDR().as_ptr().cast(), chunk, D::REQUEST)
            };
            self.regs.MDER().write(|w| w.set_RDDE(true));
            if let Some(next) = chunks.peek() {
                self.wait_tx_ready_async().await?;
                self.push(cmd::RECEIVE, (next.len() - 1) as u8);
            }
            self.wait_dma_async(&mut transfer).await?;
            self.regs.MDER().write(|_| {});
        }
        Ok(())
    }

    async fn wait_dma_async(&self, transfer: &mut Transfer<'_, Async>) -> Result<(), Error> {
        core::future::poll_fn(|cx| {
            self.state.waker.register(cx.waker());
            critical_section::with(|_| {
                self.regs.MIER().modify(|w| {
                    w.set_NDIE(true);
                    w.set_ALIE(true);
                    w.set_FEIE(true);
                    w.set_PLTIE(true);
                });
            });
            self.check_error()?;
            Pin::new(&mut *transfer).poll(cx).map_err(Error::Dma)
        })
        .await
    }

    async fn dma_address(&self, address: Address, read: bool, restart: bool) -> Result<(), Error> {
        for (command, data) in address_commands(address, read, restart) {
            self.wait_tx_ready_async().await?;
            self.push(command, data);
        }
        Ok(())
    }
}
