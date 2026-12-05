//! A blocking driver has no async transfers: nothing forwards its interrupt.

use consortium_hal_imx9::Peri;
use consortium_hal_imx9::can::{Can, Config, Frame};
use consortium_hal_imx9::peripherals::CAN1;

async fn transmit(peri: Peri<'static, CAN1>, frame: Frame) {
    let mut bus = Can::new_blocking(peri, 80_000_000, Config::default()).unwrap();
    let _ = bus.transmit(&frame).await;
}

fn main() {
    let _ = transmit;
}
