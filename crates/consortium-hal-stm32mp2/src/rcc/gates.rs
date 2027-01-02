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

use super::Gate;
use crate::pac::common::{RW, Reg};

#[derive(Clone, Copy)]
pub(super) struct GateState {
    users: u16,
    /// The `EN`/`LPEN` bits that were already set before the first reference.
    found: u32,
}

/// Run-mode and sleep-mode enables. A clock gated off in sleep would stop an
/// async driver (or the time driver) while the core waits in WFI.
fn mask(gate: Gate) -> u32 {
    (1 << gate.enable_bit) | gate.low_power_enable_bit.map_or(0, |bit| 1 << bit)
}

impl GateState {
    pub(super) const NEW: Self = Self { users: 0, found: 0 };

    pub(super) fn enable(&mut self, reg: Reg<u32, RW>, gate: Gate) {
        let users = consortium_core::log::unwrap!(
            self.users.checked_add(1),
            "RCC gate reference count overflow"
        );
        if self.users == 0 {
            let mask = mask(gate);
            let old = reg.read();
            self.found = old & mask;
            if self.found != mask {
                reg.write_value(old | mask);
                // Complete the enable before the caller accesses the peripheral.
                let _ = reg.read();
            }
        }
        self.users = users;
    }

    pub(super) fn disable(&mut self, reg: Reg<u32, RW>, gate: Gate) {
        self.users = consortium_core::log::unwrap!(
            self.users.checked_sub(1),
            "RCC gate reference count underflow"
        );
        let opened = mask(gate) & !self.found;
        if self.users == 0 && opened != 0 {
            reg.modify(|value| *value &= !opened);
        }
    }

    pub(super) fn reset(&self, reg: Reg<u32, RW>, gate: Gate) -> bool {
        let Some(bit) = gate.reset_bit else {
            return false;
        };
        if self.users > 1 {
            return false;
        }
        let mask = 1 << bit;
        reg.modify(|value| *value |= mask);
        reg.modify(|value| *value &= !mask);
        let _ = reg.read();
        true
    }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
mod live {
    use core::cell::RefCell;

    use critical_section::Mutex;

    use super::{Gate, GateState, RW, Reg};
    use crate::chip::{RCC_BASE, RCC_GATE_COUNT};

    static GATES: Mutex<RefCell<[GateState; RCC_GATE_COUNT]>> =
        Mutex::new(RefCell::new([GateState::NEW; RCC_GATE_COUNT]));

    fn with_gate<T>(gate: Gate, f: impl FnOnce(&mut GateState, Reg<u32, RW>) -> T) -> T {
        critical_section::with(|cs| {
            let addr = (RCC_BASE + usize::from(gate.offset)) as *mut u32;
            // SAFETY: The generated descriptor names a mapped RCC register.
            let reg = unsafe { Reg::from_ptr(addr) };
            f(&mut GATES.borrow(cs).borrow_mut()[gate.index], reg)
        })
    }

    /// Acquire a local reference to a gate. The first reference sets its run-mode
    /// `EN` and sleep-mode `LPEN` bits.
    ///
    /// # Safety
    ///
    /// The platform must grant access to the register. No other core or
    /// untracked local code may change the gate register while the reference is held.
    pub unsafe fn enable(gate: Gate) {
        with_gate(gate, |state, reg| state.enable(reg, gate));
    }

    /// Release an enable reference. The final release restores the `EN` and `LPEN`
    /// bits it found.
    ///
    /// # Safety
    ///
    /// The caller must own a reference acquired with [`enable`] and must be
    /// finished using the gated hardware. The platform must still grant access.
    pub unsafe fn disable(gate: Gate) {
        with_gate(gate, |state, reg| state.disable(reg, gate));
    }

    /// Pulse a peripheral's reset. Returns false if the gate has no reset
    /// bit or more than one local reference.
    ///
    /// # Safety
    ///
    /// The platform must grant access and the caller must have exclusive
    /// control of the entire reset domain, including hardware sharing the gate.
    pub unsafe fn reset(gate: Gate) -> bool {
        with_gate(gate, |state, reg| state.reset(reg, gate))
    }
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
pub use live::{disable, enable, reset};
