//! An async input from a pad assigned with its edge and a binding for that
//! pad's EXTI line, used through `embedded-hal-async`.

use consortium_hal_stm32mp2::gpio::{self, Edge, Input, Polarity};
use consortium_hal_stm32mp2::peripherals::PA6;
use consortium_hal_stm32mp2::{Peri, bind_interrupts};
use embedded_hal_async::digital::Wait;

bind_interrupts!(struct Irqs {
    EXTI1_6 => gpio::InterruptHandler<PA6>;
});

async fn edges(pad: Peri<'static, PA6>) {
    let pin = unsafe { gpio::assign_interrupt(pad, Polarity::ActiveHigh, Edge::Both, &[]) }.unwrap();
    let mut input = Input::new(pin, Irqs);
    input.wait().await;
    input.wait_for_rising_edge().await.unwrap();
    Wait::wait_for_low(&mut input).await.unwrap();
}

fn main() {
    let _ = edges;
}
