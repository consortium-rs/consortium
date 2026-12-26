// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
use consortium_hal_stm32mp2::gpio::Output;
#[consortium_runtime_mcu::main]
async fn main(_spawner: embassy_executor::Spawner) {
    let (p, _channels) = init(Config::default());
    let mut led = Output::new(p.LED);
    loop {
        led.set_active();
        embassy_time::Timer::after_millis(500).await;
        led.set_inactive();
        embassy_time::Timer::after_millis(500).await;
    }
}
