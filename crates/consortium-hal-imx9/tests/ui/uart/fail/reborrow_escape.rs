use consortium_hal_imx9::Peri;
use consortium_hal_imx9::peripherals::LPUART1;
use consortium_hal_imx9::uart::{Config, Uart};

fn split(peri: Peri<'_, LPUART1>) {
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
