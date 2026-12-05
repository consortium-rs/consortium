use consortium_hal_stm32mp2::Peri;
use consortium_hal_stm32mp2::peripherals::USART2;
use consortium_hal_stm32mp2::uart::{Config, Uart};

const HW: consortium_hal_stm32mp2::uart::HwConfig = consortium_hal_stm32mp2::uart::HwConfig {
    clock_hz: 24_000_000,
    swap_rx_tx: false,
    device: None,
};

async fn read(peri: Peri<'_, USART2>) {
    let uart = Uart::new_blocking(
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri, HW) },
        Config::default(),
    )
    .unwrap();
    let (_, mut rx) = uart.split();
    let _ = rx.read(&mut [0]).await;
}

fn main() {
    let _ = read;
}
