//! Both SPI modes: a blocking driver from the singleton alone, reconfigured and
//! dropped to hand the instance back, then an async one from a binding.

use embassy_embedded_hal::SetConfig;
use embedded_hal::spi::{MODE_3, SpiBus as _};
use consortium_hal_imx9::mode::{Async, Blocking};
use consortium_hal_imx9::peripherals::LPSPI1;
use consortium_hal_imx9::spi::{self, Config, Spi};
use consortium_hal_imx9::{Peri, bind_interrupts};

bind_interrupts!(struct Irqs {
    LPSPI1 => spi::InterruptHandler<LPSPI1>;
});

async fn modes(mut peri: Peri<'_, LPSPI1>) {
    {
        let mut spi: Spi<'_, Blocking> =
            Spi::new_blocking(peri.reborrow(), 24_000_000, Config::default()).unwrap();
        let mut config = Config::default();
        config.mode = MODE_3;
        config.frequency = 4_000_000;
        spi.set_config(&config).unwrap();
        let _ = spi.write(&[0x9f]);
    }
    // The first driver is gone, so the instance can be driven again.
    let mut spi: Spi<'_, Async> = Spi::new(peri, Irqs, 24_000_000, Config::default()).unwrap();
    let _ = embedded_hal::spi::SpiBus::transfer_in_place(&mut spi, &mut [0]);
    let _ = embedded_hal_async::spi::SpiBus::write(&mut spi, &[0x9f]).await;
}

fn main() {
    let _ = modes;
}
