use core::mem;

use consortium_hal_imx9::peripherals::LPUART1;
use consortium_hal_imx9::uart::{
    BufferedInterruptHandler, BufferedUart, Config, DataBits, InterruptHandler, Uart, Uart9,
};
use consortium_hal_imx9::{Peri, bind_interrupts};
use embassy_embedded_hal::SetConfig;

const HW: consortium_hal_imx9::uart::HwConfig = consortium_hal_imx9::uart::HwConfig {
    clock_hz: 24_000_000,
    device: None,
};

bind_interrupts!(struct Irqs {
    LPUART1 => InterruptHandler<LPUART1>, BufferedInterruptHandler<LPUART1>;
});

async fn modes(mut peri: Peri<'_, LPUART1>, ring: &'static mut [u8]) {
    let mut uart = Uart::new_blocking(
        unsafe { consortium_hal_imx9::Assigned::new(peri.reborrow(), HW) },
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
        unsafe { consortium_hal_imx9::Assigned::new(peri.reborrow(), HW) },
        Irqs,
        Config::default(),
    )
    .unwrap();
    let (mut tx, mut rx) = uart.split();
    tx.flush().await.unwrap();
    rx.read(&mut [0]).await.unwrap();
    drop((tx, rx));

    let mut single_wire = Config::default();
    single_wire.half_duplex = true;
    single_wire.data_bits = DataBits::Nine;
    let mut uart = Uart9::new(
        unsafe { consortium_hal_imx9::Assigned::new(peri.reborrow(), HW) },
        Irqs,
        single_wire,
    )
    .unwrap();
    uart.set_transmit_direction(true);
    uart.write_word(0x101).await.unwrap();
    uart.flush().await.unwrap();
    uart.set_transmit_direction(false);
    drop(uart);

    let mut borrowed_ring = [0; 32];
    BufferedUart::with_buffer(
        unsafe { consortium_hal_imx9::Assigned::new(peri.reborrow(), HW) },
        Irqs,
        Config::default(),
        &mut borrowed_ring,
        |uart| mem::forget(uart.split()),
    )
    .unwrap();
    borrowed_ring.fill(0);

    let mut uart = BufferedUart::new(
        unsafe { consortium_hal_imx9::Assigned::new(peri, HW) },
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
