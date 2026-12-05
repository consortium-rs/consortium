//! A blocking driver has no async transfers: nothing forwards its interrupt.

use consortium_hal_stm32mp2::Peri;
use consortium_hal_stm32mp2::i3c::{BusMode, Config, I3c};
use consortium_hal_stm32mp2::peripherals::I3C1;

async fn write(peri: Peri<'static, I3C1>) {
    let mut bus = I3c::new_blocking(peri, 64_000_000, Config::default()).unwrap();
    let _ = bus.write(0x30, &[0], BusMode::I3cSdr).await;
}

fn main() {
    let _ = write;
}
