//! A binding for another pin's EXTI line does not arm this pin's.

use consortium_hal_stm32mp2::gpio::{self, Edge, Input, Polarity};
use consortium_hal_stm32mp2::peripherals::{PA5, PA6};
use consortium_hal_stm32mp2::{Peri, bind_interrupts};

bind_interrupts!(struct Irqs {
    EXTI1_5 => gpio::InterruptHandler<PA5>;
});

fn arm(pad: Peri<'static, PA6>) {
    let pin = unsafe { gpio::assign_interrupt(pad, Polarity::ActiveHigh, Edge::Rising, &[]) }.unwrap();
    let _ = Input::new(pin, Irqs);
}

fn main() {
    let _ = arm;
}
