//! Both SPI modes: a blocking driver from the singleton alone, reconfigured and
//! dropped to hand the instance back, then an async one from a binding.

use consortium_hal_imx9::mode::{Async, Blocking};
use consortium_hal_imx9::peripherals::LPSPI1;
use consortium_hal_imx9::spi::{self, Config, Spi};
use consortium_hal_imx9::{Peri, bind_interrupts};
use embassy_embedded_hal::SetConfig;
use embedded_hal::spi::{MODE_3, SpiBus as _};

bind_interrupts!(struct Irqs {
    LPSPI1 => spi::InterruptHandler<LPSPI1>;
});

async fn modes(mut peri: Peri<'_, LPSPI1>) {
    {
        let mut spi: Spi<'_, Blocking> = Spi::new_blocking(
            unsafe { consortium_hal_imx9::Assigned::new(peri.reborrow(), HW) },
            Config::default(),
        )
        .unwrap();
        let mut config = Config::default();
        config.mode = MODE_3;
        config.frequency = 4_000_000;
        spi.set_config(&config).unwrap();
        let _ = spi.write(&[0x9f]);
    }
    // The first driver is gone, so the instance can be driven again.
    let mut spi: Spi<'_, Async> = Spi::new(
        unsafe { consortium_hal_imx9::Assigned::new(peri, HW) },
        Irqs,
        Config::default(),
    )
    .unwrap();
    let _ = embedded_hal::spi::SpiBus::transfer_in_place(&mut spi, &mut [0]);
    let _ = embedded_hal_async::spi::SpiBus::write(&mut spi, &[0x9f]).await;
}

const HW: consortium_hal_imx9::spi::HwConfig = consortium_hal_imx9::spi::HwConfig {
    clock_hz: 24_000_000,
    gpio_pcs: None,
    active_high_pcs: 0,
};

fn main() {
    let _ = modes;
}
