//! A blocking driver has no async transfers: nothing forwards its interrupt.

use consortium_hal_stm32mp2::Peri;
use consortium_hal_stm32mp2::i3c::{BusMode, Config, I3c};
use consortium_hal_stm32mp2::peripherals::I3C1;

const HW: consortium_hal_stm32mp2::i3c::HwConfig = consortium_hal_stm32mp2::i3c::HwConfig {
    clock_hz: 64_000_000,
    push_pull_hz: 4_000_000,
    i2c_hz: 400_000,
};

async fn write(peri: Peri<'static, I3C1>) {
    let mut bus = I3c::new_blocking(
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri, HW) },
        Config::default(),
    )
    .unwrap();
    let _ = bus.write(0x30, &[0], BusMode::I3cSdr).await;
}

fn main() {
    let _ = write;
}
