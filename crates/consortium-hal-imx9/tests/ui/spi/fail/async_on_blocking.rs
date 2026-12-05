//! A blocking driver has no async transfers: nothing forwards its interrupt.

use consortium_hal_imx9::Peri;
use consortium_hal_imx9::peripherals::LPSPI1;
use consortium_hal_imx9::spi::{Config, Spi};

async fn write(peri: Peri<'static, LPSPI1>) {
    let mut spi = Spi::new_blocking(peri, 24_000_000, Config::default()).unwrap();
    let _ = embedded_hal_async::spi::SpiBus::write(&mut spi, &[0]).await;
}

fn main() {
    let _ = write;
}
