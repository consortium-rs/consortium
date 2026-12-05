use core::mem;

use consortium_hal_imx9::peripherals::LPUART1;
use consortium_hal_imx9::uart::{
    BufferedInterruptHandler, BufferedUart, Config, InterruptHandler, Uart,
};
use consortium_hal_imx9::{Peri, bind_interrupts};
use embassy_embedded_hal::SetConfig;

bind_interrupts!(struct Irqs {
    LPUART1 => InterruptHandler<LPUART1>, BufferedInterruptHandler<LPUART1>;
});

const CLOCK: u32 = 24_000_000;

async fn modes(mut peri: Peri<'_, LPUART1>, ring: &'static mut [u8]) {
    let mut uart = Uart::new_blocking(peri.reborrow(), CLOCK, Config::default()).unwrap();
    uart.set_config(&Config { baudrate: 9_600 }).unwrap();
    embedded_io::Write::flush(&mut uart).unwrap();
    drop(uart);

    let uart = Uart::new(peri.reborrow(), Irqs, CLOCK, Config::default()).unwrap();
    let (mut tx, mut rx) = uart.split();
    tx.flush().await.unwrap();
    rx.read(&mut [0]).await.unwrap();
    drop((tx, rx));

    let mut borrowed_ring = [0; 32];
    BufferedUart::with_buffer(
        peri.reborrow(),
        Irqs,
        CLOCK,
        Config::default(),
        &mut borrowed_ring,
        |uart| mem::forget(uart.split()),
    )
    .unwrap();
    borrowed_ring.fill(0);

    let mut uart = BufferedUart::new(peri, Irqs, CLOCK, Config::default(), ring).unwrap();
    uart.set_config(&Config { baudrate: 9_600 }).unwrap();
    embedded_io_async::Write::flush(&mut uart).await.unwrap();
}

fn main() {
    let _ = modes;
}
