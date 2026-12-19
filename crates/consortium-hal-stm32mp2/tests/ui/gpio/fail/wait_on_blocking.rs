//! A polled input has no edge to wait on.

use consortium_hal_stm32mp2::gpio::{Initial, Input, InputMode, Polarity};
use consortium_hal_stm32mp2::peripherals::PA6;
use consortium_hal_stm32mp2::Peri;

async fn wait(pad: Peri<'static, PA6>) {
    let pin = unsafe {
        consortium_hal_stm32mp2::gpio::assign::<InputMode, _>(pad, Polarity::ActiveHigh, Initial::Inactive, &[])
    }
    .unwrap();
    let mut input = Input::new_blocking(pin);
    input.wait().await;
}

fn main() {
    let _ = wait;
}
