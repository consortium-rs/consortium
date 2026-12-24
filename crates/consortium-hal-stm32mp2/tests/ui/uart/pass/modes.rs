use core::mem;

use consortium_hal_stm32mp2::peripherals::USART2;
use consortium_hal_stm32mp2::uart::{
    BufferedInterruptHandler, BufferedUart, Config, InterruptHandler, Uart,
};
use consortium_hal_stm32mp2::{Peri, bind_interrupts};
use embassy_embedded_hal::SetConfig;

const HW: consortium_hal_stm32mp2::uart::HwConfig = consortium_hal_stm32mp2::uart::HwConfig {
    swap_rx_tx: false,
    device: None,
};

bind_interrupts!(struct Irqs {
    USART2 => InterruptHandler<USART2>, BufferedInterruptHandler<USART2>;
});

async fn modes(mut peri: Peri<'_, USART2>, ring: &'static mut [u8]) {
    let mut uart = Uart::new_blocking(
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri.reborrow(), HW) },
        Config::default(),
    )
    .unwrap();
    uart.set_config(&Config {
        baudrate: 9_600,
        ..Config::default()
    })
    .unwrap();
    embedded_io::Write::flush(&mut uart).unwrap();
    drop(uart);

    let uart = Uart::new(
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri.reborrow(), HW) },
        Irqs,
        Config::default(),
    )
    .unwrap();
    let (mut tx, mut rx) = uart.split();
    tx.flush().await.unwrap();
    rx.read(&mut [0]).await.unwrap();
    drop((tx, rx));

    let mut borrowed_ring = [0; 32];
    BufferedUart::with_buffer(
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri.reborrow(), HW) },
        Irqs,
        Config::default(),
        &mut borrowed_ring,
        |uart| mem::forget(uart.split()),
    )
    .unwrap();
    borrowed_ring.fill(0);

    let mut uart = BufferedUart::new(
        unsafe { consortium_hal_stm32mp2::Assigned::new(peri, HW) },
        Irqs,
        Config::default(),
        ring,
    )
    .unwrap();
    uart.set_config(&Config {
        baudrate: 9_600,
        ..Config::default()
    })
    .unwrap();
    embedded_io_async::Write::flush(&mut uart).await.unwrap();
}

fn main() {
    let _ = modes;
}
