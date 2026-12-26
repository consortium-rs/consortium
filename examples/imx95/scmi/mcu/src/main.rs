// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
use consortium_hal_imx9::hal::pmi::{ClockId, ClockProvider};
include!("../../../../shared/sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(_spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default());
    let mut platform = p.PLATFORM;
    // BUSAON on the i.MX 95 System Manager.
    let rate = platform.rate(ClockId(43)).await;
    defmt::info!("BUSAON rate: {}", defmt::Debug2Format(&rate));
    publish(c.SENSOR).await
}
