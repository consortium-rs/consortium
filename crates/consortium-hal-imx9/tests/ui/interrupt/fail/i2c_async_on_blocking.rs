//! A blocking driver has no async transfers: nothing forwards its interrupt.

use consortium_hal_imx9::Peri;
use consortium_hal_imx9::i2c::{Config, I2c};
use consortium_hal_imx9::peripherals::LPI2C1;

const HW: consortium_hal_imx9::i2c::HwConfig = consortium_hal_imx9::i2c::HwConfig {
    clock_hz: 24_000_000,
    frequency: 100_000,
};

async fn write(peri: Peri<'static, LPI2C1>) {
    let mut i2c = I2c::new_blocking(
        unsafe { consortium_hal_imx9::Assigned::new(peri, HW) },
        Config::default(),
    )
    .unwrap();
    let _ = embedded_hal_async::i2c::I2c::write(&mut i2c, 0x50u8, &[0]).await;
}

fn main() {
    let _ = write;
}
