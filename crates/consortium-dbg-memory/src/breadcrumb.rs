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

//! The i.MX 93 secure stage's progress marker.
//!
//! Until user code's logger writes the `CDBG` descriptor, the secure stage that runs
//! before it (`consortium-pmi-cmse`'s `reset.rs`) reports through the same header, so
//! a firmware that never gets to log still says where it stopped:
//!
//! ```text
//! Offset  Size  Progress             Fault
//! 0x00    4     0x5EC0_00nn          0x5EC0_F0nn  (nn: the last step reached)
//! 0x06    4     -                    SFAR, low halfword first
//! 0x0A    2     -                    CFSR, low halfword
//! 0x0C    2     -                    SFSR, low halfword
//! ```
//!
//! The same handler serves the stage's CMSE services after the handover, and takes the
//! SecureFault when non-secure code reaches a secure address. The header is `CDBG` by
//! then, so a fault there leaves that magic's first byte as the step.

use core::fmt;

use crate::utils::{rv_u16, rv_u32};

/// Bytes of the header a breadcrumb occupies.
const SIZE: usize = 0x0E;
const MARK: u32 = 0x5EC0_0000;
const FAULT: u32 = 0xF000;
/// The stage's last marker, written before it grants OCRAM and hands over.
const HANDOVER: u8 = 3;
const SFSR_SFARVALID: u16 = 1 << 6;

/// How far the secure stage got, read from the ring's header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Breadcrumb {
    /// The last step the stage reported.
    pub step: u8,
    /// The fault that stopped it, if one did.
    pub fault: Option<SecureFault>,
}

/// The secure fault registers the stage's handler saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecureFault {
    /// SecureFault status, low halfword. Zero when another exception was taken.
    pub sfsr: u16,
    /// SecureFault address, if `sfsr` says it is valid.
    pub sfar: Option<u32>,
    /// MemManage and BusFault status (`CFSR`'s low halfword).
    pub cfsr: u16,
}

impl Breadcrumb {
    /// Reads a breadcrumb from the start of a debug region, or `None` if its first
    /// word is not one.
    ///
    /// # Safety
    /// `base` must be valid for reads of `len` bytes and mapped uncached.
    pub unsafe fn read(base: *const u8, len: usize) -> Option<Self> {
        if len < SIZE {
            return None;
        }
        // SAFETY: the caller guarantees `len` readable bytes, which cover `SIZE`.
        let mark = unsafe { rv_u32(base, 0) };
        let step = mark as u8;
        match mark & !0xFF {
            MARK => Some(Self { step, fault: None }),
            mark if mark == MARK | FAULT => {
                // The handler writes the mark last, so the registers are there.
                core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
                // SAFETY: as above; every offset is below `SIZE`.
                let half = |offset| unsafe { rv_u16(base, offset) };
                let sfsr = half(0x0C);
                let sfar = u32::from(half(0x06)) | u32::from(half(0x08)) << 16;
                Some(Self {
                    step,
                    fault: Some(SecureFault {
                        sfsr,
                        sfar: (sfsr & SFSR_SFARVALID != 0).then_some(sfar),
                        cfsr: half(0x0A),
                    }),
                })
            }
            _ => None,
        }
    }

    /// Whether the stage ran to its handover without a fault. What is missing is then
    /// user code's logger, not the stage.
    pub fn is_complete(&self) -> bool {
        self.step == HANDOVER && self.fault.is_none()
    }
}

impl fmt::Display for Breadcrumb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_complete() {
            return write!(
                f,
                "secure stage complete after step {HANDOVER}; user code has not started the debug ring"
            );
        }
        match (self.step, self.fault) {
            (step, Some(_)) if step > HANDOVER => {
                // Non-secure code reaching a secure address lands here too, so do
                // not blame a service.
                f.write_str("fault after the secure stage handed over")?;
            }
            (step, _) => {
                write!(f, "secure stage stopped after step {step}")?;
                f.write_str(match step {
                    0 => " (entered, revoke or state initialization pending)",
                    1 => " (entered, grants revoked)",
                    2 => " (reset configuration applied)",
                    HANDOVER => " (granting OCRAM and handing over)",
                    _ => " (unknown step)",
                })?;
            }
        }
        let Some(fault) = self.fault else {
            return Ok(());
        };
        if fault.sfsr == 0 {
            return write!(f, "; fault, CFSR {:#06x}", fault.cfsr);
        }
        write!(f, "; SecureFault, SFSR {:#04x}", fault.sfsr)?;
        match fault.sfar {
            Some(sfar) => write!(f, ", SFAR {sfar:#010x}"),
            None => f.write_str(", no SFAR"),
        }
    }
}
