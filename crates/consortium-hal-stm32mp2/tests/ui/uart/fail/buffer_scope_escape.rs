use consortium_hal_stm32mp2::peripherals::USART2;
use consortium_hal_stm32mp2::uart::{BufferedInterruptHandler, BufferedUart, Config};
use consortium_hal_stm32mp2::{Peri, bind_interrupts};

const HW: consortium_hal_stm32mp2::uart::HwConfig = consortium_hal_stm32mp2::uart::HwConfig {
    clock_hz: 24_000_000,
    swap_rx_tx: false,
    device: None,
};

bind_interrupts!(struct Irqs {
    USART2 => BufferedInterruptHandler<USART2>;
});

fn split(peri: Peri<'_, USART2>) {
    let mut ring = [0; 32];
    let _ = BufferedUart::with_buffer(
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri, HW) },
        Irqs,
        Config::default(),
        &mut ring,
        |uart| uart.split().1,
    );
}

fn main() {
    let _ = split;
}
