// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
#[path = "../../../../shared/mcu_hil.rs"]
mod hil;
mod serial_bus_check;
include!("../../../../../shared/hil/sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default());
    hil::launched();
    serial_bus_check::run(p.SPI1, p.I2C1, p.I2C3, p.HPDMA3_Channel0, p.HPDMA3_Channel1).await;
    exercise(spawner, c, |_| {}).await
}
