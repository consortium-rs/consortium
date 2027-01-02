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

//! Interrupt-driven I²C target with clock stretching.

use super::{
    Address, Binding, ConfigError, Error, Instance, InterruptHandler, InterruptSignal, Line, Peri,
    Poll, State, poll_fn, signal,
};
use super::{I2C, I2C_ISR, PhantomData, disable};

/// Direction of the controller's address phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Command {
    /// The controller wants the target to transmit.
    Read,
    /// The controller wants the target to receive.
    Write,
    /// The controller addressed all targets that accept general calls.
    GeneralCall,
}

/// Exclusive, asynchronous I²C target.
pub struct I2cTarget<'d> {
    regs: I2C,
    state: &'static State,
    line: Line,
    pending: Option<Command>,
    _claim: crate::claim::Claim,
    _borrow: PhantomData<&'d mut ()>,
}

impl<'d> I2cTarget<'d> {
    /// Listen on a platform-assigned instance. The target uses clock
    /// stretching while waiting for the application to handle a command.
    pub fn new<T: Instance + InterruptSignal<signal::irq> + 'd>(
        peri: impl crate::IntoAssigned<Assigned = crate::Assigned<'d, T>>,
        irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        address: Address,
        general_call: bool,
    ) -> Result<Self, ConfigError> {
        crate::claim::check::<T>().map_err(ConfigError::NotGranted)?;
        let (peri, _) = peri.into_assigned().into_parts();
        // SAFETY: Assigned proves that this instance has the bus pins and clock.
        unsafe { Self::new_raw(peri, irqs, address, general_call) }
    }

    /// Initialize a target on a raw singleton.
    ///
    /// # Safety
    ///
    /// The platform must grant the instance, clock it and configure its bus pins.
    pub unsafe fn new_raw<T: Instance + InterruptSignal<signal::irq>>(
        peri: Peri<'d, T>,
        _irqs: impl Binding<T::Interrupt, InterruptHandler<T>>,
        address: Address,
        general_call: bool,
    ) -> Result<Self, ConfigError> {
        let (address, ten_bit) = match address {
            Address::Seven(address @ 0x08..=0x77) => (u16::from(address), false),
            Address::Ten(address @ 0..=0x3ff) => (address, true),
            _ => return Err(ConfigError::InvalidTargetAddress),
        };
        let _ = peri;
        let claim = crate::claim::enable::<T>().map_err(ConfigError::NotGranted)?;
        let r = T::regs();
        disable(r);
        r.CR1().write(|w| w.set_GCEN(general_call));
        r.CR2().write(|_| {});
        r.OAR2().write(|w| w.set_OA2EN(false));
        // Clearing PE does not clear OA1EN. Disable matching before
        // updating the address and address mode.
        r.OAR1().modify(|w| w.set_OA1EN(false));
        r.OAR1().write(|w| {
            w.set_OA1(if ten_bit { address } else { address << 1 });
            w.set_OA1MODE(ten_bit);
            w.set_OA1EN(true);
        });
        r.CR1().modify(|w| w.set_PE(true));
        // SAFETY: The binding connects the vector and peripheral IRQs are masked.
        unsafe { crate::interrupt::enable_line(T::LINE) };
        Ok(Self {
            regs: r,
            state: T::state(),
            line: T::LINE,
            pending: None,
            _claim: claim,
            _borrow: PhantomData,
        })
    }

    /// Wait for an address match. Call the corresponding response method
    /// before listening for a new address match.
    pub async fn listen(&mut self) -> Result<Command, Error> {
        if self.pending.is_some() {
            return Err(Error::UnexpectedCommand);
        }
        let mut guard = TargetGuard(self.regs, true);
        let status = self.wait(None).await?;
        self.regs.ICR().write(|w| {
            w.set_STOPCF(true);
            w.set_NACKCF(true);
        });
        let command = if status.DIR() {
            Command::Read
        } else if status.ADDCODE() == 0 {
            Command::GeneralCall
        } else {
            Command::Write
        };
        self.regs.ICR().write(|w| w.set_ADDRCF(true));
        self.pending = Some(command);
        guard.1 = false;
        Ok(command)
    }

    /// Transmit bytes until STOP or a repeated START. If the controller reads
    /// past the end of the response, transmit `0xff` for the remaining bytes.
    /// Returns the number of response bytes supplied to the peripheral.
    pub async fn respond_to_read(&mut self, bytes: &[u8]) -> Result<usize, Error> {
        if self.pending != Some(Command::Read) {
            return Err(Error::UnexpectedCommand);
        }
        let command = self.pending.take();
        let mut guard = TargetGuard(self.regs, true);
        let mut sent = 0;
        loop {
            let status = self.wait(command).await?;
            if transfer_ended(status) {
                break;
            }
            let byte = bytes.get(sent).copied().unwrap_or(0xff);
            self.regs.TXDR().write(|w| w.set_TXDATA(byte));
            sent += usize::from(sent < bytes.len());
        }
        self.regs.ISR().write(|w| w.set_TXE(true));
        guard.1 = false;
        Ok(sent)
    }

    /// Receive a write or general call until STOP or a repeated START.
    /// Excess bytes are drained before returning `TargetBufferTooSmall`.
    pub async fn respond_to_write(&mut self, buffer: &mut [u8]) -> Result<usize, Error> {
        if !matches!(self.pending, Some(Command::Write | Command::GeneralCall)) {
            return Err(Error::UnexpectedCommand);
        }
        let command = self.pending.take();
        let mut guard = TargetGuard(self.regs, true);
        let mut received = 0;
        let mut overflow = false;
        loop {
            let status = self.wait(command).await?;
            // The final byte can be pending in the same snapshot as STOP.
            if status.RXNE() {
                let byte = self.regs.RXDR().read().RXDATA();
                if let Some(slot) = buffer.get_mut(received) {
                    *slot = byte;
                    received += 1;
                } else {
                    overflow = true;
                }
            } else {
                break;
            }
        }
        guard.1 = false;
        if overflow {
            return Err(Error::TargetBufferTooSmall);
        }
        Ok(received)
    }

    async fn wait(&self, command: Option<Command>) -> Result<I2C_ISR, Error> {
        poll_fn(|cx| {
            self.state.waker.register(cx.waker());
            critical_section::with(|_| {
                self.regs.CR1().modify(|w| {
                    w.set_ERRIE(true);
                    w.set_ADDRIE(true);
                    w.set_STOPIE(command.is_some());
                    w.set_TXIE(command == Some(Command::Read));
                    w.set_RXIE(matches!(
                        command,
                        Some(Command::Write | Command::GeneralCall)
                    ));
                });
                let status = self.regs.ISR().read();
                let ready = match command {
                    None => status.ADDR(),
                    Some(Command::Read) => transfer_ended(status) || status.TXIS(),
                    Some(Command::Write | Command::GeneralCall) => {
                        transfer_ended(status) || status.RXNE()
                    }
                };
                if status.BERR() || status.ARLO() || status.OVR() {
                    mask_interrupts(self.regs);
                    Poll::Ready(Err(Error::Bus))
                } else if ready {
                    mask_interrupts(self.regs);
                    Poll::Ready(Ok(status))
                } else {
                    Poll::Pending
                }
            })
        })
        .await
    }
}

fn transfer_ended(status: I2C_ISR) -> bool {
    status.STOPF() || status.ADDR()
}

fn mask_interrupts(r: I2C) {
    r.CR1().modify(|w| {
        w.set_ADDRIE(false);
        w.set_RXIE(false);
        w.set_TXIE(false);
        w.set_STOPIE(false);
        w.set_ERRIE(false);
    });
}

impl Drop for I2cTarget<'_> {
    fn drop(&mut self) {
        crate::interrupt::disable_line(self.line);
        let r = self.regs;
        mask_interrupts(r);
        disable(r);
    }
}

/// Release a stretched bus when a response or listener is cancelled.
struct TargetGuard(I2C, bool);

impl Drop for TargetGuard {
    fn drop(&mut self) {
        if !self.1 {
            return;
        }
        critical_section::with(|_| mask_interrupts(self.0));
        disable(self.0);
        self.0.ICR().write(|w| {
            w.set_ADDRCF(true);
            w.set_STOPCF(true);
            w.set_NACKCF(true);
            w.set_BERRCF(true);
            w.set_ARLOCF(true);
            w.set_OVRCF(true);
        });
        self.0.CR1().modify(|w| w.set_PE(true));
    }
}
