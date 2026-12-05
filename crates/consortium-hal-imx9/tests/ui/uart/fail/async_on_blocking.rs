use consortium_hal_imx9::Peri;
use consortium_hal_imx9::peripherals::LPUART1;
use consortium_hal_imx9::uart::{Config, Uart};

const HW: consortium_hal_imx9::uart::HwConfig = consortium_hal_imx9::uart::HwConfig {
    clock_hz: 24_000_000,
    device: None,
};

async fn read(peri: Peri<'_, LPUART1>) {
    let uart = Uart::new_blocking(
        unsafe { consortium_hal_imx9::Assigned::new(peri, HW) },
        Config::default(),
    )
    .unwrap();
    let (_, mut rx) = uart.split();
    let _ = rx.read(&mut [0]).await;
}

fn main() {
    let _ = read;
}
