//! An async input from a pad assigned with its edge and a binding for its
//! port's interrupt 1, used through `embedded-hal-async`.

use consortium_hal_imx9::gpio::{self, Edge, Input, Polarity};
use consortium_hal_imx9::peripherals::{CCM_CLKO1, GPIO3};
use consortium_hal_imx9::{Peri, bind_interrupts};
use embedded_hal_async::digital::Wait;

bind_interrupts!(struct Irqs {
    GPIO3_1 => gpio::InterruptHandler<GPIO3>;
});

async fn edges(pad: Peri<'static, CCM_CLKO1>) {
    let pin = unsafe { gpio::assign_interrupt(pad, Polarity::ActiveHigh, Edge::Both, &[]) }.unwrap();
    let mut input = Input::new(pin, Irqs);
    input.wait().await;
    input.wait_for_falling_edge().await.unwrap();
    Wait::wait_for_high(&mut input).await.unwrap();
}

fn main() {
    let _ = edges;
}
