//! Both CAN modes: a blocking driver from the singleton alone, reconfigured and
//! dropped to hand the instance back, then an async one from a binding, split
//! into halves that keep the async API.

use consortium_hal_stm32mp2::can::{self, Can, Config};
use consortium_hal_stm32mp2::mode::{Async, Blocking};
use consortium_hal_stm32mp2::peripherals::FDCAN1;
use consortium_hal_stm32mp2::{Peri, bind_interrupts};
use embassy_embedded_hal::SetConfig;
use embedded_can::nb::Can as _;

bind_interrupts!(struct Irqs {
    FDCAN1_IT0 => can::InterruptHandler<FDCAN1>;
});

// Stands in for the `CAN_SRAM` window; nothing here runs.
const RAM: *mut () = 0x4031_0000 as *mut ();

async fn modes(mut peri: Peri<'_, FDCAN1>) {
    {
        let mut bus: Can<'_, Blocking> = Can::new_blocking(
            unsafe { consortium_hal_stm32mp2::Assigned::new(peri.reborrow(), HW) },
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
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri, HW) },
        Irqs,
        Config::default(),
    )
    .unwrap();
    let (mut tx, mut rx) = bus.split();
    let frame = rx.receive().await.unwrap();
    let _ = tx.transmit(&frame).await;
}

const HW: consortium_hal_stm32mp2::can::HwConfig = consortium_hal_stm32mp2::can::HwConfig {
    msg_ram_base: RAM,
    msg_ram_offset: 0,
};

async fn fd_modes(mut peri: Peri<'_, FDCAN1>) {
    let config = Config::default();
    let fd = can::FdConfig::default();
    {
        let mut bus = Can::new_blocking_fd(
            unsafe { consortium_hal_stm32mp2::Assigned::new(peri.reborrow(), HW) },
            config,
            fd,
        )
        .unwrap();
        let _: nb::Result<can::FdFrame, _> = bus.receive();
    }
    let bus = Can::new_fd(
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri, HW) },
        Irqs,
        config,
        fd,
    )
    .unwrap();
    let (mut tx, mut rx) = bus.split();
    let frame: can::FdFrame = rx.receive().await.unwrap();
    let _ = tx.transmit(&frame).await;
}

fn main() {
    let _ = modes;
    let _ = fd_modes;
}
