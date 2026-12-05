//! Both I2C modes: a blocking driver from the singleton alone, an async one
//! from a binding, and a reborrowed singleton handed back after a drop.

use consortium_hal_imx9::i2c::{self, Config, I2c};
use consortium_hal_imx9::mode::{Async, Blocking};
use consortium_hal_imx9::peripherals::{LPI2C1, LPI2C2};
use consortium_hal_imx9::{Peri, bind_interrupts};
use embedded_hal::i2c::I2c as _;

const HW: consortium_hal_imx9::i2c::HwConfig = consortium_hal_imx9::i2c::HwConfig {
    clock_hz: 24_000_000,
    frequency: 100_000,
};

bind_interrupts!(struct Irqs {
    LPI2C1 => i2c::InterruptHandler<LPI2C1>;
});

fn blocking(mut peri: Peri<'_, LPI2C2>) {
    {
        let mut i2c: I2c<'_, Blocking> = I2c::new_blocking(
            unsafe { consortium_hal_imx9::Assigned::new(peri.reborrow(), HW) },
            Config::default(),
        )
        .unwrap();
        let _ = i2c.write(0x50u8, &[0]);
    }
    // The first driver is gone, so the instance can be driven again.
    let _ = I2c::new_blocking(
        unsafe { consortium_hal_imx9::Assigned::new(peri, HW) },
        Config::default(),
    );
}

async fn asynchronous(peri: Peri<'static, LPI2C1>) {
    let mut i2c: I2c<'_, Async> = I2c::new(
        unsafe { consortium_hal_imx9::Assigned::new(peri, HW) },
        Irqs,
        Config::default(),
    )
    .unwrap();
    // Both the blocking and the async transfers are available.
    let _ = embedded_hal::i2c::I2c::write(&mut i2c, 0x50u8, &[0]);
    let _ = embedded_hal_async::i2c::I2c::write(&mut i2c, 0x50u8, &[0]).await;
}

fn main() {
    let _ = (blocking, asynchronous);
}
