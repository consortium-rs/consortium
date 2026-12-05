use consortium_hal_imx9::peripherals::LPUART1;
use consortium_hal_imx9::uart::{BufferedInterruptHandler, BufferedUart, Config};
use consortium_hal_imx9::{Peri, bind_interrupts};

bind_interrupts!(struct Irqs {
    LPUART1 => BufferedInterruptHandler<LPUART1>;
});

fn split(peri: Peri<'_, LPUART1>) {
    let mut ring = [0; 32];
    let _ = BufferedUart::with_buffer(
        peri,
        Irqs,
        24_000_000,
        Config::default(),
        &mut ring,
        |uart| uart.split().1,
    );
}

fn main() {
    let _ = split;
}
