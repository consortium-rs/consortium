use consortium_hal_imx9::peripherals::LPUART1;
use consortium_hal_imx9::uart::{BufferedInterruptHandler, BufferedUart, Config};
use consortium_hal_imx9::{Peri, bind_interrupts};

const HW: consortium_hal_imx9::uart::HwConfig = consortium_hal_imx9::uart::HwConfig {
    clock_hz: 24_000_000,
    device: None,
};

bind_interrupts!(struct Irqs {
    LPUART1 => BufferedInterruptHandler<LPUART1>;
});

fn split(peri: Peri<'_, LPUART1>) {
    let mut ring = [0; 32];
    let _ = BufferedUart::with_buffer(
        unsafe { consortium_hal_imx9::Assigned::new(peri, HW) },
        Irqs,
        Config::default(),
        &mut ring,
        |uart| uart.split().1,
    );
}

fn main() {
    let _ = split;
}
