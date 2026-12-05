//! A blocking driver has no async transfers: nothing forwards its interrupt.

use consortium_hal_stm32mp2::Peri;
use consortium_hal_stm32mp2::can::{Can, Config, Frame};
use consortium_hal_stm32mp2::peripherals::FDCAN1;

// Stands in for the `CAN_SRAM` window; nothing here runs.
const RAM: *mut () = 0x4031_0000 as *mut ();

async fn transmit(peri: Peri<'static, FDCAN1>, frame: Frame) {
    let mut bus = Can::new_blocking(
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri, HW) },
        Config::default(),
    )
    .unwrap();
    let _ = bus.transmit(&frame).await;
}

const HW: consortium_hal_stm32mp2::can::HwConfig = consortium_hal_stm32mp2::can::HwConfig {
    clock_hz: 80_000_000,
    msg_ram_base: RAM,
    msg_ram_offset: 0,
};

fn main() {
    let _ = transmit;
}
