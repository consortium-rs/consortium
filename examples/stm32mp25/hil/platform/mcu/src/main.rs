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
    let (p, c) = init(Config::default());
    hil::launched();
    platform_check::run(p.USART6, p.ORANGE_LED, p.USER2).await;
    i2c_check::run(p.I2C1).await;
    exercise(spawner, c, |_| {}).await
}
