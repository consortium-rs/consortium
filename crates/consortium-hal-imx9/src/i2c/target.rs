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
use super::{LPI2C, PhantomData};
use crate::pac::peripherals::lpi2c::LPI2C_SSR;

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
    regs: LPI2C,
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
        r.MIER().write(|_| {});
        r.MCR().write(|w| w.set_MEN(false));
        r.SCR().write(|w| w.set_RST(true));
        r.SCR().write(|_| {});
        r.SAMR().write(|w| w.set_ADDR0(address));
        r.SCFGR1().write(|w| {
            w.set_ADDRCFG(u8::from(ten_bit));
            w.set_ADRSTALL(true);
            w.set_RXSTALL(true);
            w.set_TXDSTALL(true);
            w.set_GCEN(general_call);
        });
        r.SCR().write(|w| w.set_SEN(true));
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
        self.regs.SSR().write(|w| {
            w.set_SDF(true);
            w.set_RSF(true);
            w.set_GCF(status.GCF());
        });
        let addr = self.regs.SASR().read().RADDR();
        let command = if addr & 1 != 0 {
            Command::Read
        } else if status.GCF() {
            Command::GeneralCall
        } else {
            Command::Write
        };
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
            self.regs.STDR().write(|w| w.set_DATA(byte));
            sent += usize::from(sent < bytes.len());
        }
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
            if status.RDF() {
                let byte = self.regs.SRDR().read().DATA();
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

    async fn wait(&self, command: Option<Command>) -> Result<LPI2C_SSR, Error> {
        poll_fn(|cx| {
            self.state.waker.register(cx.waker());
            critical_section::with(|_| {
                self.regs.SIER().write(|w| {
                    w.set_BEIE(true);
                    w.set_FEIE(true);
                    w.set_AVIE(true);
                    w.set_RSIE(command.is_some());
                    w.set_SDIE(command.is_some());
                    w.set_TDIE(command == Some(Command::Read));
                    w.set_RDIE(matches!(
                        command,
                        Some(Command::Write | Command::GeneralCall)
                    ));
                });
                let status = self.regs.SSR().read();
                let ready = match command {
                    None => status.AVF(),
                    Some(Command::Read) => transfer_ended(status) || status.TDF(),
                    Some(Command::Write | Command::GeneralCall) => {
                        transfer_ended(status) || status.RDF()
                    }
                };
                if status.BEF() || status.FEF() {
                    mask_interrupts(self.regs);
                    Poll::Ready(Err(Error::Fifo))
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

fn transfer_ended(status: LPI2C_SSR) -> bool {
    status.RSF() || status.SDF() || status.AVF()
}

fn mask_interrupts(r: LPI2C) {
    r.SIER().write(|_| {});
}

pub(super) fn service_interrupt(r: LPI2C) -> bool {
    let status = r.SSR().read();
    let irq = r.SIER().read();
    let fired = (irq.AVIE() && status.AVF())
        || (irq.RDIE() && status.RDF())
        || (irq.TDIE() && status.TDF())
        || (irq.RSIE() && status.RSF())
        || (irq.SDIE() && status.SDF())
        || (irq.BEIE() && status.BEF())
        || (irq.FEIE() && status.FEF());
    if fired {
        mask_interrupts(r);
    }
    fired
}

impl Drop for I2cTarget<'_> {
    fn drop(&mut self) {
        crate::interrupt::disable_line(self.line);
        let r = self.regs;
        mask_interrupts(r);
        r.SCR().write(|_| {});
    }
}

/// Release a stretched bus when a response or listener is cancelled.
struct TargetGuard(LPI2C, bool);

impl Drop for TargetGuard {
    fn drop(&mut self) {
        if !self.1 {
            return;
        }
        critical_section::with(|_| mask_interrupts(self.0));
        let addresses = self.0.SAMR().read();
        let config = self.0.SCFGR1().read();
        self.0.SCR().write(|w| w.set_RST(true));
        self.0.SCR().write(|_| {});
        self.0.SAMR().write_value(addresses);
        self.0.SCFGR1().write_value(config);
        self.0.SCR().write(|w| w.set_SEN(true));
    }
}
