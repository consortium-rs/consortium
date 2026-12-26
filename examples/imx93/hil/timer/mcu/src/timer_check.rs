// SPDX-License-Identifier: Apache-2.0
//! HWCHK-E1.6. GPIO loopback through the TPM4 quadrature decoder.

use consortium_hal_imx9::Assigned;
use consortium_hal_imx9::gpio::{self, Output, OutputMode};
use consortium_hal_imx9::peripherals::TPM4;
use consortium_hal_imx9::timer::{Channel, InputFilter, OnePulse, Qei, Timer};
use embassy_time::Timer as Delay;

pub async fn run(
    timer: Assigned<'static, TPM4>,
    a: gpio::Assigned<'static, OutputMode>,
    b: gpio::Assigned<'static, OutputMode>,
) {
    let mut a = Output::new(a);
    let mut b = Output::new(b);
    let Ok(timer) = Timer::new(timer) else {
        defmt::error!("HIL E16 FAIL TPM4 claim");
        return;
    };
    let qei = Qei::new(timer, u32::MAX, InputFilter::NONE);
    let start = qei.count();
    a.set_high();
    Delay::after_millis(2).await;
    b.set_high();
    Delay::after_millis(2).await;
    a.set_low();
    Delay::after_millis(2).await;
    b.set_low();
    Delay::after_millis(2).await;
    let delta = qei.count().wrapping_sub(start) as i32;
    if delta.unsigned_abs() != 4 {
        defmt::error!("HIL E16 FAIL quadrature delta={=i32}", delta);
        return;
    }

    let timer = qei.free();
    let ticks_per_ms = timer.clock_hz() / 1_000;
    let mut pulse = OnePulse::new(timer, 0, Channel::Ch2, ticks_per_ms, ticks_per_ms);
    pulse.trigger();
    Delay::after_millis(10).await;
    if !pulse.is_complete() {
        defmt::error!("HIL E16 FAIL one-pulse overflow missing");
        return;
    }
    defmt::info!("HIL E16 PASS quadrature and one-pulse overflow");
}
