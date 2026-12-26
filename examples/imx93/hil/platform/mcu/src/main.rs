// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
#[path = "../../../../shared/mcu_hil.rs"]
mod hil;
#[path = "../../../../shared/i2c_check.rs"]
mod i2c_check;
#[path = "../../../../shared/platform_check.rs"]
mod platform_check;
include!("../../../../../shared/hil/sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (mut p, c) = init(Config::default());
    hil::launched();
    platform_check::run(
        &mut p.LPUART2,
        &mut p.LPI2C4,
        p.PROBE_OUT,
        p.PROBE_IN,
        p.PLATFORM,
    )
    .await;
    i2c_check::run(p.LPI2C4).await;
    exercise(spawner, c, |_| {}).await
}
