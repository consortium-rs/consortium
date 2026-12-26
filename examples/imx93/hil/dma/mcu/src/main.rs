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
    dma_check::run(p.TPM1, p.DMA3_CH23, p.DMA3_CH24).await;
    i2c_check::run(p.LPI2C4).await;
    exercise(spawner, c, |_| {}).await
}
