// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
mod dwt_trace;
#[path = "../../../../shared/mcu_hil.rs"]
mod hil;
mod runtime_check;
include!("../../../../../shared/hil/sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default());
    hil::launched();
    runtime_check::run(p.EDGE_DRIVE, p.EDGE_SENSE).await;
    exercise(spawner, c, |_| {}).await
}
