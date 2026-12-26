// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
mod dma_check;
#[path = "../../../../shared/mcu_hil.rs"]
mod hil;
mod irq_check;
include!("../../../../../shared/hil/sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default());
    hil::launched();
    dma_check::run(p.LPUART3).await;
    irq_check::run().await;
    exercise(spawner, c, irq_check::after_ring).await
}
