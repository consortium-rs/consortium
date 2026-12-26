// SPDX-License-Identifier: Apache-2.0

#![no_std]
#![no_main]

#[path = "../../../../shared/fault.rs"]
mod fault;
consortium_runtime_mcu::include_generated!();
#[path = "../../../../shared/mcu_hil.rs"]
mod hil;
mod timer_check;
include!("../../../../../shared/hil/sensor.rs");

#[consortium_runtime_mcu::main]
async fn main(spawner: embassy_executor::Spawner) -> Result<(), ConsortiumError> {
    let (p, c) = init(Config::default());
    hil::launched();
    timer_check::run(p.TIM2, p.TIMER_PHASE_A, p.TIMER_PHASE_B).await;
    exercise(spawner, c, |_| {}).await
}
