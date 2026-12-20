// Copyright 2026 Ethan Wu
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

//! The Embassy time driver on the core's SysTick (SUP-D5).
//!
//! `[profile] time_driver = "systick"` selects it: generated `init()` installs
//! [`SysTickTimeDriver`] with [`systick_time_driver!`](crate::systick_time_driver),
//! starts it with `start` at `core_frequency`, and defines the `SysTick` exception vector, which
//! calls `on_interrupt`. The time base and alarm logic are
//! `consortium_hal::time::ReloadTimeDriver`'s; this module is the register model.
//!
//! SysTick counts the processor clock, which `core_frequency` reads. On the
//! i.MX 93 CM33 that is `m33_root`, sampled live from the CCM. On the i.MX 95/952
//! M7 it is the System Manager's `M7` root ([`clock::CORE_CLOCK`](crate::clock),
//! SUP-D5.1), which the M7 cannot read itself: generated `init()` reads it over
//! SCMI into the rate snapshot before the driver starts.

#[cfg(all(target_arch = "arm", target_os = "none"))]
use consortium_hal::time::ReloadCounter;
use consortium_hal::time::ReloadTimeDriver;

/// The SysTick time driver.
pub type SysTickTimeDriver = ReloadTimeDriver<SysTick>;

/// `SYST_CSR.ENABLE`.
#[cfg(all(target_arch = "arm", target_os = "none"))]
const ENABLE: u32 = 1 << 0;
/// `SYST_CSR.TICKINT`: raise the SysTick exception on the count to zero.
#[cfg(all(target_arch = "arm", target_os = "none"))]
const TICKINT: u32 = 1 << 1;
/// `SYST_CSR.CLKSOURCE`: count the processor clock.
#[cfg(all(target_arch = "arm", target_os = "none"))]
const CLKSOURCE: u32 = 1 << 2;
/// `SYST_CSR.COUNTFLAG`, cleared by the read that returns it.
#[cfg(all(target_arch = "arm", target_os = "none"))]
const COUNTFLAG: u32 = 1 << 16;
/// `ICSR.PENDSTCLR`.
#[cfg(all(target_arch = "arm", target_os = "none"))]
const PENDSTCLR: u32 = 1 << 25;

/// The core's SysTick, as a [`ReloadCounter`].
///
/// It is the core's own timer, not a chip peripheral, so it has no singleton:
/// `start` makes one and gives it to the driver.
pub struct SysTick {
    _private: (),
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
impl SysTick {
    fn regs() -> &'static cortex_m::peripheral::syst::RegisterBlock {
        // SAFETY: SYST is the core's architectural SysTick block, always mapped;
        // the shared reference only performs volatile register accesses.
        unsafe { &*cortex_m::peripheral::SYST::PTR }
    }
}

// SAFETY: `start` makes the only `SysTick`, and its contract excludes every
// other user of the block. `COUNTFLAG` is read here alone, so each count to zero
// is reported once; `restart` writes `CVR`, which clears the counter and the flag
// without a count to zero, and clears a pending exception.
#[cfg(all(target_arch = "arm", target_os = "none"))]
unsafe impl ReloadCounter for SysTick {
    const MAX_LAP: u32 = 1 << 24;

    fn value(&self) -> u32 {
        Self::regs().cvr.read()
    }

    fn take_wrap(&self) -> bool {
        Self::regs().csr.read() & COUNTFLAG != 0
    }

    fn set_reload(&self, reload: u32) {
        // SAFETY: RVR is 24 bits wide; the driver keeps `reload` below MAX_LAP.
        unsafe { Self::regs().rvr.write(reload) };
    }

    fn restart(&self) {
        // SAFETY: any write clears CVR and COUNTFLAG; the next clock loads RVR.
        unsafe { Self::regs().cvr.write(0) };
        // SAFETY: SCB is the core's architectural block, always mapped.
        let scb = unsafe { &*cortex_m::peripheral::SCB::PTR };
        // SAFETY: ICSR's write-one bits act alone; PENDSTCLR touches only
        // SysTick's pending state.
        unsafe { scb.icsr.write(PENDSTCLR) };
    }

    fn start(&self, reload: u32) {
        let regs = Self::regs();
        // SAFETY: SysTick is stopped while it is programmed; RVR is 24 bits.
        unsafe { regs.csr.write(0) };
        // SAFETY: as above.
        unsafe { regs.rvr.write(reload) };
        self.restart();
        // SAFETY: start counting the processor clock with the exception enabled.
        unsafe { regs.csr.write(ENABLE | TICKINT | CLKSOURCE) };
    }
}

/// The rate SysTick counts: on i.MX 93 the CM33's `m33_root`, read live from
/// the CCM; on i.MX 95/952 the M7 root from the installed rate snapshot.
///
/// # Panics
///
/// On i.MX 93, if the root is off or its parent cannot be read; on i.MX 95/952,
/// if no snapshot holding the core clock is installed.
#[cfg(all(target_arch = "arm", target_os = "none"))]
pub fn core_frequency() -> u32 {
    let rate = consortium_core::log::unwrap!(
        crate::clock::core_frequency(),
        "the core clock is unknown (i.MX 95/952: not in the rate snapshot)"
    );
    consortium_core::log::unwrap!(u32::try_from(rate.whole_hz()).ok(), "core clock")
}

/// Start `driver` on SysTick, counting `clock_hz` (normally `core_frequency`),
/// with the SysTick exception at `priority`.
///
/// # Safety
///
/// Call it once, before anything waits on time. Nothing else may use SysTick:
/// not `cortex_m::Peripherals::SYST`, nor a second driver.
///
/// # Panics
///
/// If `clock_hz` is not an integer multiple of the Embassy tick rate.
#[cfg(all(target_arch = "arm", target_os = "none"))]
pub unsafe fn start(driver: &'static SysTickTimeDriver, clock_hz: u32, priority: u8) {
    // SAFETY: the SCB handle is used for this one write; the caller excludes every
    // other SysTick user.
    let mut scb = unsafe { cortex_m::Peripherals::steal() }.SCB;
    // SAFETY: the exception is not yet enabled, so no priority-based critical
    // section depends on its priority.
    unsafe { scb.set_priority(cortex_m::peripheral::scb::SystemHandler::SysTick, priority) };
    driver.start(SysTick { _private: () }, clock_hz);
}

#[doc(hidden)]
pub use embassy_time_driver::time_driver_impl as __time_driver_impl;

/// Install a [`SysTickTimeDriver`] as the global Embassy time driver.
///
/// ```rust,ignore
/// consortium_hal_imx9::systick_time_driver!(TIME_DRIVER);
///
/// // In init:
/// let clock = consortium_hal_imx9::systick::core_frequency();
/// unsafe { consortium_hal_imx9::systick::start(&TIME_DRIVER, clock, 0x80) };
///
/// // The vector:
/// #[unsafe(no_mangle)]
/// extern "C" fn SysTick() {
///     TIME_DRIVER.on_interrupt();
/// }
/// ```
#[macro_export]
macro_rules! systick_time_driver {
    ($driver:ident) => {
        $crate::systick::__time_driver_impl!(
            static $driver: $crate::systick::SysTickTimeDriver =
                $crate::systick::SysTickTimeDriver::new()
        );
    };
}
