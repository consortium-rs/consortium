// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();

/// Secure alias of system TCM. The generated SAU regions leave it Secure, so a
/// Non-secure read is an attribution violation. `run.sh` expects it in SFAR.
const SECURE_ADDRESS: *const u32 = 0x3000_0000 as *const u32;

#[consortium_runtime_mcu::main]
async fn main(_spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (_p, _c) = init(Config::default());
    defmt::info!("reading a Secure address on purpose");
    embassy_time::Timer::after_millis(100).await;
    // SAFETY: the access is aligned and has no side effect. The core refuses it
    // before the bus and enters the Secure fault handler, which never returns.
    let value = unsafe { SECURE_ADDRESS.read_volatile() };
    defmt::panic!("the Secure read returned {=u32:#010x}", value);
}
