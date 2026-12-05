use consortium_hal_stm32mp2::Peri;
use consortium_hal_stm32mp2::peripherals::USART2;
use consortium_hal_stm32mp2::uart::{Config, Uart};

const HW: consortium_hal_stm32mp2::uart::HwConfig = consortium_hal_stm32mp2::uart::HwConfig {
    clock_hz: 24_000_000,
    swap_rx_tx: false,
    device: None,
};

fn split(peri: Peri<'_, USART2>) {
    let tx = {
        let mut peri = peri;
        let uart = Uart::new_blocking(
            unsafe { consortium_hal_stm32mp2::Assigned::new(peri.reborrow(), HW) },
            Config::default(),
        )
        .unwrap();
        uart.split().0
    };
    drop(tx);
}

fn main() {
    let _ = split;
}
