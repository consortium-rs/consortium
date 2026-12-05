//! A blocking driver has no async transfers: nothing forwards its interrupt.

use consortium_hal_imx9::Peri;
use consortium_hal_imx9::can::{Can, Config, Frame};
use consortium_hal_imx9::peripherals::CAN1;

async fn transmit(peri: Peri<'static, CAN1>, frame: Frame) {
    let mut bus = Can::new_blocking(
        unsafe { consortium_hal_imx9::Assigned::new(peri, HW) },
        Config::default(),
    )
    .unwrap();
    let _ = bus.transmit(&frame).await;
}

const HW: consortium_hal_imx9::can::HwConfig = consortium_hal_imx9::can::HwConfig {
    clock_hz: 80_000_000,
};

fn main() {
    let _ = transmit;
}
