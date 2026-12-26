// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
include!("../../../../shared/sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(_spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (_p, c) = init(Config::default());
    publish(c.SENSOR).await
}
