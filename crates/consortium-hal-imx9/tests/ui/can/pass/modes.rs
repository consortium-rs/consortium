//! Both CAN modes: a blocking driver from the singleton alone, reconfigured and
//! dropped to hand the instance back, then an async one from a binding, split
//! into halves that keep the async API.

use consortium_hal_imx9::can::{self, Can, Config};
use consortium_hal_imx9::mode::{Async, Blocking};
use consortium_hal_imx9::peripherals::CAN1;
use consortium_hal_imx9::{Peri, bind_interrupts};
use embassy_embedded_hal::SetConfig;
use embedded_can::nb::Can as _;

bind_interrupts!(struct Irqs {
    CAN1 => can::InterruptHandler<CAN1>;
});

async fn modes(mut peri: Peri<'_, CAN1>) {
    {
        let mut bus: Can<'_, Blocking> = Can::new_blocking(
            unsafe { consortium_hal_imx9::Assigned::new(peri.reborrow(), HW) },
            Config::default(),
        )
        .unwrap();
        let mut config = Config::default();
        config.bitrate = 250_000;
        bus.set_config(&config).unwrap();
        let _ = bus.receive();
    }
    // The first driver is gone, so the instance can be driven again.
    let bus: Can<'_, Async> = Can::new(
        unsafe { consortium_hal_imx9::Assigned::new(peri, HW) },
        Irqs,
        Config::default(),
    )
    .unwrap();
    let (mut tx, mut rx) = bus.split();
    let frame = rx.receive().await.unwrap();
    let _ = tx.transmit(&frame).await;
}

const HW: consortium_hal_imx9::can::HwConfig = consortium_hal_imx9::can::HwConfig {
    clock_hz: 80_000_000,
};

fn main() {
    let _ = modes;
}
