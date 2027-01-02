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

//! The 128-bit silicon ID returned by EdgeLock Enclave GET_INFO.
//!
//! Construct a [Reader] only on a board granting the selected MU and a
//! dedicated, uncached information buffer to both the caller and ELE. Read
//! once at startup. [uid] returns the last successful result without I/O.
//! Protocol source: NXP imx-sm eec232878ab7, drivers/ele/fsl_ele.c,
//! ELE_InfoGet and ELE_Call. SM owns the clocks on the M7 platforms.

use crate::Peri;
use core::cell::Cell;
use critical_section::Mutex;

#[cfg(any(feature = "mimx95", feature = "mimx952"))]
use crate::peripherals::ELE_MU5_MUA as Mailbox;
#[cfg(feature = "mimx93")]
use crate::peripherals::MU_RT__S3MUA as Mailbox;

/// Number of words in the chip ID.
pub const WORDS: usize = 4;
/// Size in bytes of NXP's ele_info_t, including fields after the UID.
pub const INFO_BYTES: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Uid([u32; WORDS]);

impl Uid {
    pub const fn from_words(words: [u32; WORDS]) -> Self {
        Self(words)
    }
    pub const fn words(&self) -> [u32; WORDS] {
        self.0
    }
    /// ELE record order, little-endian within each word.
    pub fn to_bytes(&self) -> [u8; 16] {
        let mut out = [0; 16];
        for (chunk, word) in out.chunks_exact_mut(4).zip(self.0) {
            chunk.copy_from_slice(&word.to_le_bytes());
        }
        out
    }
    /// Uppercase hex in the same order as the SM monitor's ele info.
    pub fn serial(&self) -> [u8; 32] {
        let mut out = [0; 32];
        for (digits, word) in out.chunks_exact_mut(8).zip(self.0) {
            for (i, digit) in digits.iter_mut().enumerate() {
                *digit = b"0123456789ABCDEF"[((word >> (28 - 4 * i)) & 15) as usize];
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error {
    Unavailable,
    InvalidBuffer,
    Busy,
    Timeout,
    InvalidResponse(u32),
    EleStatus(u32),
    InvalidInfo(u32),
    InvalidUid,
    InterruptTimeout {
        rx_status: u32,
    },
    UnexpectedInterrupt,
    /// An earlier transaction failed. A late ELE write may still arrive.
    Quarantined,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "ELE UID: {self:?}")
    }
}
impl core::error::Error for Error {}

static CACHED: Mutex<Cell<Option<Uid>>> = Mutex::new(Cell::new(None));

/// Return the cached identifier, or [Error::Unavailable] before a successful read.
pub fn uid() -> Result<Uid, Error> {
    critical_section::with(|cs| CACHED.borrow(cs).get().ok_or(Error::Unavailable))
}

// Byte offsets common to the S3MU and MU Side A windows. Only the first
// four transmit registers and two receive registers are used.
const TCR: usize = 0x120;
const TSR: usize = 0x124;
const RCR: usize = 0x128;
const RSR: usize = 0x12c;
const TR: usize = 0x200;
const RR: usize = 0x280;
const REQUEST: u32 = 0x17da_0406;
const RESPONSE: u32 = 0xe1da_0206;

trait Io {
    fn load(&mut self, offset: usize) -> u32;
    fn store(&mut self, offset: usize, value: u32);
    fn prepare(&mut self);
    fn info(&self, index: usize) -> u32;
    fn arm(&mut self);
    fn interrupt(&self) -> Option<bool>;
    fn disarm(&mut self);
}

fn wait(budget: &mut u32, mut ready: impl FnMut() -> bool) -> Result<(), Error> {
    while *budget > 0 {
        *budget -= 1;
        if ready() {
            return Ok(());
        }
        core::hint::spin_loop();
    }
    Err(Error::Timeout)
}

fn exchange(io: &mut impl Io, address: u32, mut budget: u32, irq: bool) -> Result<Uid, Error> {
    if budget == 0 {
        return Err(Error::Timeout);
    }
    if io.load(RCR) != 0 || io.load(TCR) != 0 || io.load(RSR) != 0 || io.load(TSR) & 15 != 15 {
        return Err(Error::Busy);
    }
    io.prepare();
    if irq {
        io.arm();
    }
    for (i, value) in [REQUEST, 0, address, INFO_BYTES].into_iter().enumerate() {
        io.store(TR + 4 * i, value);
    }
    if irq {
        let result = wait(&mut budget, || io.interrupt().is_some());
        io.disarm();
        if result.is_err() {
            return Err(Error::InterruptTimeout {
                rx_status: io.load(RSR),
            });
        }
        if io.interrupt() != Some(true) {
            return Err(Error::UnexpectedInterrupt);
        }
    }
    wait(&mut budget, || io.load(RSR) & 1 != 0)?;
    let header = io.load(RR);
    if header != RESPONSE {
        return Err(Error::InvalidResponse(header));
    }
    wait(&mut budget, || io.load(RSR) & 2 != 0)?;
    let status = io.load(RR + 4);
    if status & 0xff != 0xd6 || status >> 16 != 0 {
        return Err(Error::EleStatus(status));
    }
    core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
    let info = io.info(0);
    if info & 0xff != 0xda || !(28..=INFO_BYTES).contains(&(info >> 16)) {
        return Err(Error::InvalidInfo(info));
    }
    let words = core::array::from_fn(|i| io.info(3 + i));
    if words == [0; WORDS] || words == [u32::MAX; WORDS] {
        return Err(Error::InvalidUid);
    }
    Ok(Uid(words))
}

struct Hardware {
    buffer: *mut u32,
}

impl Io for Hardware {
    fn load(&mut self, offset: usize) -> u32 {
        // SAFETY: Reader exclusively owns this MU and uses aligned register offsets.
        unsafe { core::ptr::read_volatile((crate::chip::ELE_BASE + offset) as *const u32) }
    }
    fn store(&mut self, offset: usize, value: u32) {
        // SAFETY: Same ownership as load. The vector only masks its NVIC line.
        unsafe { core::ptr::write_volatile((crate::chip::ELE_BASE + offset) as *mut u32, value) }
    }
    fn prepare(&mut self) {
        // Clear stale results before publishing the address, including on a retry.
        for i in 0..INFO_BYTES as usize / 4 {
            // SAFETY: Reader::new reserves the entire buffer until ELE is idle.
            unsafe { self.buffer.wrapping_add(i).write_volatile(0) }
        }
        core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
    }
    fn info(&self, index: usize) -> u32 {
        // SAFETY: Only words 0 and 3..=6 are read, after a successful response.
        unsafe { self.buffer.wrapping_add(index).read_volatile() }
    }
    fn arm(&mut self) {
        irq::arm();
        self.store(RCR, 1);
    }
    fn interrupt(&self) -> Option<bool> {
        irq::result()
    }
    fn disarm(&mut self) {
        self.store(RCR, 0);
        irq::disarm();
    }
}

/// Exclusive GET_INFO client. Failed transactions quarantine the storage and
/// mailbox for the rest of this boot, even when the reader is dropped.
pub struct Reader {
    _mailbox: Peri<'static, Mailbox>,
    hw: Hardware,
    address: u32,
    failed: bool,
}

impl Reader {
    /// Bind the RT MU on i.MX 93 or ELE MU5 on i.MX 95/952.
    ///
    /// # Safety
    /// The board must grant this core exclusive access to the idle, powered
    /// mailbox (non-secure view on M33). No previous request may be in flight.
    /// Reserve 256 uncached, writable bytes exclusively for this driver and
    /// ELE at `buffer` (CPU view) and `address` (system view), including after
    /// timeout or drop. A core restart alone cannot revoke outstanding DMA.
    /// For interrupt reads also reserve the NVIC line and leave it disabled.
    pub unsafe fn new(
        mailbox: Peri<'static, Mailbox>,
        buffer: *mut u32,
        address: u32,
    ) -> Result<Self, Error> {
        if buffer.is_null()
            || (buffer as usize) % 64 != 0
            || (buffer as usize)
                .checked_add(INFO_BYTES as usize - 1)
                .is_none()
            || address % 64 != 0
            || address.checked_add(INFO_BYTES - 1).is_none()
        {
            return Err(Error::InvalidBuffer);
        }
        Ok(Self {
            _mailbox: mailbox,
            hw: Hardware { buffer },
            address,
            failed: false,
        })
    }

    /// Submit a fresh request. The budget bounds status polls across all waits.
    pub fn read(&mut self, budget: u32) -> Result<Uid, Error> {
        self.run(budget, false)
    }

    fn run(&mut self, budget: u32, irq: bool) -> Result<Uid, Error> {
        if self.failed {
            return Err(Error::Quarantined);
        }
        let value = exchange(&mut self.hw, self.address, budget, irq).inspect_err(|error| {
            self.failed = *error != Error::Busy && budget != 0;
        })?;
        critical_section::with(|cs| CACHED.borrow(cs).set(Some(value)));
        Ok(value)
    }
}

pub use irq::InterruptHandler;

mod irq {
    use super::*;
    use crate::interrupt::typelevel;
    use crate::nvic;
    #[cfg(feature = "mimx93")]
    use crate::{
        Interrupt::EDGELOCK_RT_MUA_RX as RX, interrupt::typelevel::EDGELOCK_RT_MUA_RX as RxLine,
    };
    #[cfg(not(feature = "mimx93"))]
    use crate::{Interrupt::ELE_MU5_MUA as RX, interrupt::typelevel::ELE_MU5_MUA as RxLine};
    use core::sync::atomic::{AtomicU32, Ordering};

    static EVENTS: AtomicU32 = AtomicU32::new(0);
    /// RX interrupt handler for M33 RT RX (32) or M7 ELE MU5 (26).
    pub struct InterruptHandler;
    impl typelevel::Handler<RxLine> for InterruptHandler {
        unsafe fn on_interrupt() {
            nvic::disable(RX);
            // SAFETY: The bound vector runs during the exclusive GET_INFO
            // transaction. RSR is read-only and reading it never drains RR.
            let flags =
                unsafe { core::ptr::read_volatile((crate::chip::ELE_BASE + RSR) as *const u32) };
            EVENTS.fetch_add(if flags & 1 != 0 { 1 } else { 2 }, Ordering::Release);
        }
    }
    pub(super) fn arm() {
        EVENTS.store(0, Ordering::Relaxed);
        nvic::unpend(RX);
        // SAFETY: read_interrupt requires the vector binding. The reader
        // owns this dedicated interrupt for the entire transaction.
        unsafe { nvic::enable(RX) }
    }
    pub(super) fn disarm() {
        nvic::disable(RX);
        cortex_m::asm::dsb();
        nvic::unpend(RX);
    }
    pub(super) fn result() -> Option<bool> {
        match EVENTS.load(Ordering::Acquire) {
            0 => None,
            1 => Some(true),
            _ => Some(false),
        }
    }
    impl Reader {
        /// Submit a fresh request and require one RX0 vector entry before
        /// draining either word. The calling thread must allow IRQ delivery.
        pub fn read_interrupt(
            &mut self,
            _binding: impl typelevel::Binding<RxLine, InterruptHandler>,
            budget: u32,
        ) -> Result<Uid, Error> {
            self.run(budget, true)
        }
    }
}

#[cfg(test)]
mod tests;
