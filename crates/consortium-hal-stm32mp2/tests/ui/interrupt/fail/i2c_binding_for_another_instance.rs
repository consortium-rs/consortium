//! A binding for another instance's line does not prove this one's.

use consortium_hal_stm32mp2::i2c::{self, Config, I2c};
use consortium_hal_stm32mp2::peripherals::{I2C1, I2C2};
use consortium_hal_stm32mp2::{Peri, bind_interrupts};

bind_interrupts!(struct Irqs {
    I2C2 => i2c::InterruptHandler<I2C2>;
});

fn new(peri: Peri<'static, I2C1>) {
    let _ = I2c::new(peri, Irqs, 64_000_000, Config::default());
}

fn main() {
    let _ = new;
}
