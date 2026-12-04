use consortium_hal_stm32mp2::Peri;
use consortium_hal_stm32mp2::peripherals::USART2;
use consortium_hal_stm32mp2::uart::{Config, Uart};

fn split(peri: Peri<'_, USART2>) {
    let tx = {
        let mut peri = peri;
        let uart = Uart::new_blocking(peri.reborrow(), 24_000_000, Config::default()).unwrap();
        uart.split().0
    };
    drop(tx);
}

fn main() {
    let _ = split;
}
