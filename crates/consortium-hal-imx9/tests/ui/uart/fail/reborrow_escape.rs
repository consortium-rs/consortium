use consortium_hal_imx9::Peri;
use consortium_hal_imx9::peripherals::LPUART1;
use consortium_hal_imx9::uart::{Config, Uart};

const HW: consortium_hal_imx9::uart::HwConfig = consortium_hal_imx9::uart::HwConfig {
    clock_hz: 24_000_000,
    device: None,
};

fn split(peri: Peri<'_, LPUART1>) {
    let tx = {
        let mut peri = peri;
        let uart = Uart::new_blocking(
            unsafe { consortium_hal_imx9::Assigned::new(peri.reborrow(), HW) },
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
