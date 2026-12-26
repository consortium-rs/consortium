// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
mod dma_check;
#[path = "../../../../shared/mcu_hil.rs"]
mod hil;
#[path = "../../../../shared/i2c_check.rs"]
mod i2c_check;
include!("../../../../../shared/hil/sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default());
    hil::launched();
    dma_check::run(p.TIM3).await;
    i2c_check::run(p.I2C1).await;
    exercise(spawner, c, |_| {}).await
}
