//! Interrupt 0 is Linux's: a binding for it does not arm an edge.

use consortium_hal_imx9::gpio::{self, Edge, Input, Polarity};
use consortium_hal_imx9::peripherals::{CCM_CLKO1, GPIO3};
use consortium_hal_imx9::{Peri, bind_interrupts};

bind_interrupts!(struct Irqs {
    GPIO3_0 => gpio::InterruptHandler<GPIO3>;
});

fn arm(pad: Peri<'static, CCM_CLKO1>) {
    let pin = unsafe { gpio::assign_interrupt(pad, Polarity::ActiveHigh, Edge::Rising, &[]) }.unwrap();
    let _ = Input::new(pin, Irqs);
}

fn main() {
    let _ = arm;
}
