//! Both I3C modes: a blocking driver from the singleton alone, reconfigured and
//! dropped to hand the instance back, then an async one from a binding.

use embassy_embedded_hal::SetConfig;
use consortium_hal_stm32mp2::i3c::{self, BusMode, Config, I3c};
use consortium_hal_stm32mp2::mode::{Async, Blocking};
use consortium_hal_stm32mp2::peripherals::I3C1;
use consortium_hal_stm32mp2::{Peri, bind_interrupts};

bind_interrupts!(struct Irqs {
    I3C1 => i3c::InterruptHandler<I3C1>;
});

async fn modes(mut peri: Peri<'_, I3C1>) {
    {
        let mut bus: I3c<'_, Blocking> =
            I3c::new_blocking(peri.reborrow(), 64_000_000, Config::default()).unwrap();
        let mut config = Config::default();
        config.i2c_hz = 100_000;
        bus.set_config(&config).unwrap();
        let _ = bus.blocking_write(0x50, &[0], BusMode::I2c);
    }
    // The first driver is gone, so the instance can be driven again.
    let mut bus: I3c<'_, Async> = I3c::new(peri, Irqs, 64_000_000, Config::default()).unwrap();
    let _ = bus.blocking_write(0x30, &[0], BusMode::I3cSdr);
    let _ = bus.write(0x30, &[0], BusMode::I3cSdr).await;
}

fn main() {
    let _ = modes;
}
