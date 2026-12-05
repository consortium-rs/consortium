//! A blocking driver has no async transfers: nothing forwards its interrupt.

use consortium_hal_imx9::Peri;
use consortium_hal_imx9::peripherals::LPSPI1;
use consortium_hal_imx9::spi::{Config, Spi};

async fn write(peri: Peri<'static, LPSPI1>) {
    let mut spi = Spi::new_blocking(
        unsafe { consortium_hal_imx9::Assigned::new(peri, HW) },
        Config::default(),
    )
    .unwrap();
    let _ = embedded_hal_async::spi::SpiBus::write(&mut spi, &[0]).await;
}

const HW: consortium_hal_imx9::spi::HwConfig = consortium_hal_imx9::spi::HwConfig {
    clock_hz: 24_000_000,
    gpio_pcs: None,
    active_high_pcs: 0,
};

fn main() {
    let _ = write;
}
