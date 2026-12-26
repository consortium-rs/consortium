// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
include!("../../../../shared/uart.rs");
include!("../../../../shared/can.rs");
include!("../../../../shared/sensor.rs");
#[consortium_runtime_mcu::main]
async fn main(spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (_p, c) = init(Config::default());
    spawner.spawn(consortium_core::log::unwrap!(serial(c.SERIAL)));
    spawner.spawn(consortium_core::log::unwrap!(bus(c.BUS)));
    publish(c.SENSOR).await
}
