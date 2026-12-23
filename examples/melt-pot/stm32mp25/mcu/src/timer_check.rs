// SPDX-License-Identifier: Apache-2.0
//! HWCHK-E1.6. GPIO loopback through the TIM2 quadrature and async capture modes.

use core::{future::poll_fn, pin::pin, task::Poll};

use consortium_hal_stm32mp2::gpio::{self, Output, OutputMode};
use consortium_hal_stm32mp2::peripherals::TIM2;
use consortium_hal_stm32mp2::timer::low_level::{
    CaptureEdge, CapturePrescaler, InputCaptureSelection, InputFilter, SlaveMode, TriggerSource,
};
use consortium_hal_stm32mp2::timer::{
    Capture, CaptureInterruptHandler, Channel, InputCapture, Qei, Timer,
};
use consortium_hal_stm32mp2::{Assigned, bind_interrupts};
use embassy_time::{Duration, Timer as Delay, with_timeout};

bind_interrupts!(struct TimerIrqs {
    TIM2 => CaptureInterruptHandler<TIM2>;
});

pub async fn run(
    timer: Assigned<'static, TIM2>,
    a: gpio::Assigned<'static, OutputMode>,
    b: gpio::Assigned<'static, OutputMode>,
) {
    let mut a = Output::new(a);
    let mut b = Output::new(b);
    let Ok(timer) = Timer::new(timer) else {
        defmt::error!("HIL E16 FAIL TIM2 claim");
        return;
    };
    let rate = timer.clock_hz();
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

    let mut timer = qei.free();
    timer.stop();
    timer.set_slave_mode(SlaveMode::Disabled, TriggerSource::Internal0);
    let mut capture = InputCapture::new_async(timer, TimerIrqs, 0, u32::MAX);
    capture.configure_channel(
        Channel::Ch1,
        InputCaptureSelection::Direct,
        CaptureEdge::Rising,
        CapturePrescaler::Div1,
        InputFilter::NONE,
    );
    capture.start();
    let Some(first) = rising(&mut capture, &mut a).await else {
        defmt::error!("HIL E16 FAIL first async capture timed out");
        return;
    };
    a.set_low();
    Delay::after_millis(20).await;
    let Some(second) = rising(&mut capture, &mut a).await else {
        defmt::error!("HIL E16 FAIL second async capture timed out");
        return;
    };
    a.set_low();
    let ticks = second.value.wrapping_sub(first.value);
    if first.overcaptured || second.overcaptured || !(rate / 100..=rate / 25).contains(&ticks) {
        defmt::error!(
            "HIL E16 FAIL capture period {=u32} ticks at {=u32} Hz",
            ticks,
            rate
        );
        return;
    }
    defmt::info!(
        "HIL E16 PASS quadrature and async capture, period {=u32} ticks",
        ticks
    );
}

async fn rising(
    capture: &mut InputCapture<'_, TIM2, consortium_hal_stm32mp2::mode::Async>,
    a: &mut Output<'_>,
) -> Option<Capture> {
    let mut wait = pin!(capture.wait_for_rising_edge(Channel::Ch1));
    let pending = poll_fn(|cx| Poll::Ready(wait.as_mut().poll(cx).is_pending())).await;
    if !pending {
        return None;
    }
    a.set_high();
    with_timeout(Duration::from_millis(50), wait).await.ok()
}
