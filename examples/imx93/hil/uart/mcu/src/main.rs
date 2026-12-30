// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
#[path = "../../../../shared/mcu_hil.rs"]
mod hil;
#[path = "../../../../../shared/hil/uart.rs"]
mod uart_check;
include!("../../../../../shared/hil/sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default());
    hil::launched();
    spawner.spawn(uart_check::run(p.LPUART3, p.LPUART3_RTS_CTS, p.DMA4_CH18).unwrap());
    exercise(spawner, c, |_| uart_check::linked()).await
}
