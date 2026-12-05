//! A blocking driver has no async transfers: nothing forwards its interrupt.

use consortium_hal_stm32mp2::i2c::{Config, I2c};
use consortium_hal_stm32mp2::peripherals::I2C1;
use consortium_hal_stm32mp2::Peri;

async fn write(peri: Peri<'static, I2C1>) {
    let mut i2c = I2c::new_blocking(peri, 64_000_000, Config::default()).unwrap();
    let _ = embedded_hal_async::i2c::I2c::write(&mut i2c, 0x50, &[0]).await;
}

fn main() {
    let _ = write;
}
