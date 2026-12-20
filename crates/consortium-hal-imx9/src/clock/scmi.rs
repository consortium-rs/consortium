// SPDX-License-Identifier: Apache-2.0

//! i.MX 95/952 clocks: System Manager clock ids and the rate snapshot.
//!
//! The M7 cannot read a clock register: the System Manager owns the CCM, and
//! answers `CLOCK_RATE_GET` over SCMI. A driver constructor is synchronous and
//! an SCMI exchange blocks, so rates are read once, in generated `init()`
//! (SUP-C3.3), into a [`Clocks`] snapshot that [`frequency`] serves afterwards
//! (SUP-C3.4). Nothing is read live: with no snapshot installed, or a clock the
//! snapshot did not read, the rate is `None`.
//!
//! This crate does not depend on an SCMI agent (`consortium-pmi-scmi` depends on
//! `consortium-hal`, never the reverse), so the snapshot is filled by whoever
//! holds the agent, through [`Clocks::set`].

use core::cell::RefCell;

use critical_section::Mutex;

use super::Frequency;
use crate::chip::{SCMI_CLOCKS, SCMI_CORE_CLOCK};

/// The System Manager clock id of this core's own root (the M7's, 95 on both
/// dies), which SysTick counts (SUP-D5.1). Read into the snapshot, never gated.
pub const CORE_CLOCK: u32 = SCMI_CORE_CLOCK;

/// The System Manager clock id behind singleton `name`, shared or not.
pub const fn clock_id(name: &str) -> Option<u32> {
    match position(name) {
        Some(index) => Some(SCMI_CLOCKS[index].1),
        None => None,
    }
}

/// The clock id the claim seam gates for singleton `name`: its own root only.
/// A shared root is read into the snapshot but never gated.
pub(crate) const fn gate(name: &str) -> Option<u32> {
    match position(name) {
        Some(index) if !SCMI_CLOCKS[index].2 => Some(SCMI_CLOCKS[index].1),
        _ => None,
    }
}

const fn position(name: &str) -> Option<usize> {
    let mut i = 0;
    while i < SCMI_CLOCKS.len() {
        if eq(SCMI_CLOCKS[i].0.as_bytes(), name.as_bytes()) {
            return Some(i);
        }
        i += 1;
    }
    None
}

const fn eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Rates read from the System Manager, keyed by clock id.
///
/// Generated `init()` builds one with [`new`](Self::new), [`set`](Self::set)s
/// every clock its manifest uses (each owned peripheral's, BUSAON for the
/// LPIT1 time driver, and [`CORE_CLOCK`] for SysTick), checks them against the manifest's `expect`s, and
/// [`install`](Self::install)s it before the time driver and any driver.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Clocks {
    rates: [Option<u64>; SCMI_CLOCKS.len()],
    core: Option<u64>,
}

static SNAPSHOT: Mutex<RefCell<Option<Clocks>>> = Mutex::new(RefCell::new(None));

impl Default for Clocks {
    fn default() -> Self {
        Self::new()
    }
}

impl Clocks {
    /// A snapshot with no rate read yet.
    pub const fn new() -> Self {
        Self {
            rates: [None; SCMI_CLOCKS.len()],
            core: None,
        }
    }

    /// Record clock `id`'s rate, for every singleton it feeds, or as the core's
    /// for [`CORE_CLOCK`]. Any other id is ignored.
    pub fn set(&mut self, id: u32, hz: u64) {
        if id == CORE_CLOCK {
            self.core = Some(hz);
        }
        for (rate, &(_, clock, _)) in self.rates.iter_mut().zip(SCMI_CLOCKS) {
            if clock == id {
                *rate = Some(hz);
            }
        }
    }

    /// Clock `id`'s recorded rate in hertz.
    pub fn get(&self, id: u32) -> Option<u64> {
        if id == CORE_CLOCK {
            return self.core;
        }
        SCMI_CLOCKS
            .iter()
            .zip(&self.rates)
            .find(|&(&(_, clock, _), _)| clock == id)
            .and_then(|(_, rate)| *rate)
    }

    /// Install this snapshot for [`frequency`](super::frequency) and the time driver, replacing
    /// any earlier one.
    pub fn install(self) {
        critical_section::with(|cs| *SNAPSHOT.borrow_ref_mut(cs) = Some(self));
    }
}

/// Clock `id`'s rate in hertz from the installed snapshot.
pub fn rate(id: u32) -> Option<u64> {
    critical_section::with(|cs| SNAPSHOT.borrow_ref(cs).as_ref()?.get(id))
}

/// The core clock's rate from the installed snapshot: what SysTick counts.
pub fn core_frequency() -> Option<Frequency> {
    rate(CORE_CLOCK).map(Frequency::from_hz)
}

/// Singleton `instance`'s functional rate from the installed snapshot.
pub(super) fn frequency(instance: &str) -> Option<Frequency> {
    rate(clock_id(instance)?).map(Frequency::from_hz)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lpit1_reads_the_shared_bus_aon_root_but_gates_nothing() {
        assert_eq!(clock_id("LPIT1"), Some(43));
        assert_eq!(gate("LPIT1"), None);
        assert_eq!(clock_id("CAN1"), Some(44));
        assert_eq!(gate("CAN1"), Some(44));
        assert_eq!(gate("LPUART3"), clock_id("LPUART3"));
        // Doorbells and GPIO banks have no System Manager clock.
        assert_eq!(clock_id("MU5_MUA"), None);
        assert_eq!(clock_id("GPIO2"), None);
    }

    #[test]
    fn a_snapshot_serves_every_singleton_of_a_clock_and_nothing_unread() {
        let mut clocks = Clocks::new();
        assert_eq!(clocks.get(43), None);
        clocks.set(43, 133_333_333);
        clocks.set(0xffff, 1);
        assert_eq!(clocks.get(43), Some(133_333_333));
        assert_eq!(clocks.get(44), None);
        clocks.install();
        assert_eq!(frequency("LPIT1"), Some(Frequency::from_hz(133_333_333)));
        assert_eq!(frequency("CAN1"), None);
        assert_eq!(rate(0xffff), None);
    }

    #[test]
    fn the_core_clock_is_kept_although_no_singleton_uses_it() {
        assert_eq!(CORE_CLOCK, 95);
        assert!(SCMI_CLOCKS.iter().all(|&(_, id, _)| id != CORE_CLOCK));
        let mut clocks = Clocks::new();
        assert_eq!(clocks.get(CORE_CLOCK), None);
        clocks.set(CORE_CLOCK, 800_000_000);
        assert_eq!(clocks.get(CORE_CLOCK), Some(800_000_000));
        clocks.install();
        assert_eq!(core_frequency(), Some(Frequency::from_hz(800_000_000)));
    }
}
