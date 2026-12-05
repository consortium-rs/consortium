//! Both I2C modes: a blocking driver from the singleton alone, an async one
//! from a binding, and a reborrowed singleton handed back after a drop.

use embedded_hal::i2c::I2c as _;
use consortium_hal_stm32mp2::i2c::{self, Config, I2c};
use consortium_hal_stm32mp2::mode::{Async, Blocking};
use consortium_hal_stm32mp2::peripherals::{I2C1, I2C2};
use consortium_hal_stm32mp2::{Peri, bind_interrupts};

bind_interrupts!(struct Irqs {
    I2C1 => i2c::InterruptHandler<I2C1>;
});

fn blocking(mut peri: Peri<'_, I2C2>) {
    {
        let mut i2c: I2c<'_, I2C2, Blocking> =
            I2c::new_blocking(peri.reborrow(), 64_000_000, Config::default()).unwrap();
        let _ = i2c.write(0x50, &[0]);
    }
    // The first driver is gone, so the instance can be driven again.
    let _ = I2c::new_blocking(peri, 64_000_000, Config::default());
}

async fn asynchronous(peri: Peri<'static, I2C1>) {
    let mut i2c: I2c<'_, I2C1, Async> =
        I2c::new(peri, Irqs, 64_000_000, Config::default()).unwrap();
    // Both the blocking and the async transfers are available.
    let _ = embedded_hal::i2c::I2c::write(&mut i2c, 0x50, &[0]);
    let _ = embedded_hal_async::i2c::I2c::write(&mut i2c, 0x50, &[0]).await;
}

fn main() {
    let _ = (blocking, asynchronous);
}
