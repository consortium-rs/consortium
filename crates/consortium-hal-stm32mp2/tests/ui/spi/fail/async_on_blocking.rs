//! A blocking driver has no async transfers: nothing forwards its interrupt.

use consortium_hal_stm32mp2::Peri;
use consortium_hal_stm32mp2::peripherals::SPI1;
use consortium_hal_stm32mp2::spi::{Config, Spi};

async fn write(peri: Peri<'static, SPI1>) {
    let mut spi = Spi::new_blocking(
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri, HW) },
        Config::default(),
    )
    .unwrap();
    let _ = embedded_hal_async::spi::SpiBus::write(&mut spi, &[0]).await;
}

const HW: consortium_hal_stm32mp2::spi::HwConfig = consortium_hal_stm32mp2::spi::HwConfig {
    clock_hz: 64_000_000,
};

fn main() {
    let _ = write;
}
