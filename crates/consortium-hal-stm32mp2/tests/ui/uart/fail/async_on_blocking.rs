use consortium_hal_stm32mp2::Peri;
use consortium_hal_stm32mp2::peripherals::USART2;
use consortium_hal_stm32mp2::uart::{Config, Uart};

async fn read(peri: Peri<'_, USART2>) {
    let uart = Uart::new_blocking(peri, 24_000_000, Config::default()).unwrap();
    let (_, mut rx) = uart.split();
    let _ = rx.read(&mut [0]).await;
}

fn main() {
    let _ = read;
}
