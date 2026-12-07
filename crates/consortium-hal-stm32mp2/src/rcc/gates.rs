use super::Gate;
use crate::pac::common::{RW, Reg};

#[derive(Clone, Copy)]
pub(super) struct GateState {
    users: u16,
    was_enabled: bool,
}

impl GateState {
    pub(super) const NEW: Self = Self {
        users: 0,
        was_enabled: false,
    };

    pub(super) fn enable(&mut self, reg: Reg<u32, RW>, gate: Gate) {
        let users = self
            .users
            .checked_add(1)
            .expect("RCC gate reference count overflow");
        if self.users == 0 {
            let mask = 1 << gate.enable_bit;
            let old = reg.read();
            self.was_enabled = old & mask != 0;
            if !self.was_enabled {
                reg.write_value(old | mask);
                // Complete the enable before the caller accesses the peripheral.
                let _ = reg.read();
            }
        }
        self.users = users;
    }

    pub(super) fn disable(&mut self, reg: Reg<u32, RW>, gate: Gate) {
        self.users = self
            .users
            .checked_sub(1)
            .expect("RCC gate reference count underflow");
        if self.users == 0 && !self.was_enabled {
            reg.modify(|value| *value &= !(1 << gate.enable_bit));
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

    /// Acquire a local reference to a run-mode gate. The first reference enables it.
    ///
    /// # Safety
    ///
    /// The platform must grant access to the register. No other core or
    /// untracked local code may change the gate register while the reference is held.
    pub unsafe fn enable(gate: Gate) {
        with_gate(gate, |state, reg| state.enable(reg, gate));
    }

    /// Release an enable reference. The final release restores the original EN bit.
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
