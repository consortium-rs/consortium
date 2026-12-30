// SPDX-License-Identifier: Apache-2.0
//! HWCHK-E1.1. Jumper TX to RX and RTS to CTS.

#[cfg(feature = "imx9")]
use consortium_hal_imx9::{
    self as hal,
    peripherals::{DMA4_CH18 as RxChannel, LPUART3 as Port},
};
#[cfg(feature = "stm32mp2")]
use consortium_hal_stm32mp2::{
    self as hal,
    peripherals::{HPDMA3_Channel0 as RxChannel, USART6 as Port},
};

use consortium_core::{Chan, RecvTransport, SendTransport, Split};
use consortium_runtime_mcu::{
    consortium_ipc_uart::{UartTransport, rx_buf_len, tx_buf_len},
    static_cell::StaticCell,
};
use core::sync::atomic::{AtomicBool, Ordering};
use embassy_time::{Duration, Timer, with_timeout};
use hal::{
    Assigned,
    dma::DmaChannel,
    uart::{Config, DataBits, Parity, RtsCts, Uart, Uart9},
};

#[cfg(feature = "imx9")]
const SCRATCH: usize = 0x2048_3800;
#[cfg(feature = "stm32mp2")]
const SCRATCH: usize = 0x2006_7800;

const MTU: usize = 100;
const DEADLINE: Duration = Duration::from_secs(1);
/// Over ten character times at 115200 baud.
const QUIET: Duration = Duration::from_millis(2);

/// Linux has opened the sensor window. It zeroes the whole window when it does, which
/// would erase the DMA ring and link node below if they were already in use.
static LINKED: AtomicBool = AtomicBool::new(false);

/// Call once the IPC link is up.
pub fn linked() {
    LINKED.store(true, Ordering::Release);
}

#[repr(C, align(32))]
struct Scratch {
    #[cfg(feature = "stm32mp2")]
    node: hal::dma::DmaNode,
    ring: [u8; 512],
}

async fn check(
    mut port: Assigned<'static, Port>,
    pins: RtsCts<Port>,
    rx_channel: Assigned<'static, RxChannel>,
) -> Result<(), &'static str> {
    {
        let cfg = Config {
            data_bits: DataBits::Seven,
            parity: Parity::Even,
            ..Config::default()
        };
        let uart = Uart::new_with_rtscts(port.reborrow(), pins, crate::Irqs, cfg)
            .map_err(|_| "7E1/RTS-CTS configuration")?;
        let (mut tx, mut rx) = uart.split();
        // Nothing was sent, so an answer here means the RX line is low, driven by
        // something else, or disturbed when the UART started.
        let mut early = [0; 2];
        if let Ok(got) = with_timeout(QUIET, rx.read(&mut early)).await {
            defmt::error!(
                "E11 before sending: {} data {=[u8]:#04x}",
                defmt::Debug2Format(&got),
                early
            );
            return Err("7E1 line not idle before sending");
        }
        with_timeout(DEADLINE, async {
            tx.write(&[0x56]).await.map_err(|_| "7E1 transmit")?;
            tx.flush().await.map_err(|_| "7E1 flush")?;
            let mut received = [0; 2];
            let n = rx.read_until_idle(&mut received).await.map_err(|error| {
                defmt::error!("E11 7E1 receive: {}", defmt::Debug2Format(&error));
                "7E1 receive"
            })?;
            if n != 1 || received[0] != 0x56 {
                defmt::error!("E11 7E1 received {} bytes: {=[u8]:#04x}", n, received);
                return Err("7E1 idle or payload");
            }
            Ok(())
        })
        .await
        .map_err(|_| "7E1/RTS-CTS timeout")??;
    }
    {
        let cfg = Config {
            data_bits: DataBits::Nine,
            ..Config::default()
        };
        let mut uart =
            Uart9::new(port.reborrow(), crate::Irqs, cfg).map_err(|_| "9N1 configuration")?;
        with_timeout(DEADLINE, async {
            for word in [0x055, 0x155, 0x100, 0x1ff] {
                uart.write_word(word).await.map_err(|_| "9N1 transmit")?;
                if uart.read_word().await.map_err(|_| "9N1 receive")? != word {
                    return Err("9N1 payload");
                }
            }
            uart.flush().await.map_err(|_| "9N1 flush")
        })
        .await
        .map_err(|_| "9N1 timeout")??;
    }
    let uart = Uart::new(port, crate::Irqs, Config::default()).map_err(|_| "8N1 configuration")?;
    let (tx, rx) = uart.split();
    let mut dma = DmaChannel::new(rx_channel, crate::Irqs).map_err(|_| "DMA claim")?;
    while !LINKED.load(Ordering::Acquire) {
        Timer::after_millis(10).await;
    }
    // SAFETY: This test runs once and owns the DMA-visible tail of the
    // sensor window, which Linux no longer clears once connected. The STM32
    // link node fits in one 64 KiB link window.
    let scratch =
        unsafe { &mut *(SCRATCH as *mut core::mem::MaybeUninit<Scratch>) }.write(Scratch {
            #[cfg(feature = "stm32mp2")]
            node: hal::dma::DmaNode::new(),
            ring: [0; 512],
        });
    // SAFETY: The ring and link node are coherent, DMA-visible SRAM.
    let rx = unsafe {
        rx.into_ring_buffered::<Port, RxChannel>(
            &mut dma,
            &mut scratch.ring,
            #[cfg(feature = "stm32mp2")]
            &mut scratch.node,
        )
    }
    .map_err(|_| "DMA ring setup")?;
    // SAFETY: The UART transport accepts the whole byte range for its tag.
    let channel = unsafe { Chan::new_unchecked(7) };
    static RX_BUF: StaticCell<[u8; rx_buf_len(MTU)]> = StaticCell::new();
    static TX_BUF: StaticCell<[u8; tx_buf_len(MTU)]> = StaticCell::new();
    let transport = UartTransport::new(
        channel,
        rx,
        tx,
        RX_BUF.init([0; rx_buf_len(MTU)]),
        TX_BUF.init([0; tx_buf_len(MTU)]),
        MTU,
    )
    .map_err(|_| "UART IPC setup")?;
    let (mut tx, mut rx) = transport.split();
    let mut sent = [0; MTU];
    let mut received = [0; MTU];
    for frame in 0..10_000u32 {
        sent[..4].copy_from_slice(&frame.to_le_bytes());
        for (offset, byte) in sent.iter_mut().enumerate().skip(4) {
            *byte = frame.wrapping_add(offset as u32) as u8;
        }
        with_timeout(DEADLINE, tx.send(&sent))
            .await
            .map_err(|_| "IPC send timeout")?
            .map_err(|_| "IPC send")?;
        let len = with_timeout(DEADLINE, rx.recv(&mut received))
            .await
            .map_err(|_| "IPC receive timeout")?
            .map_err(|_| "IPC receive")?;
        if len != MTU || received != sent {
            return Err("IPC payload");
        }
    }
    Ok(())
}

#[embassy_executor::task]
pub async fn run(
    port: Assigned<'static, Port>,
    pins: RtsCts<Port>,
    dma: Assigned<'static, RxChannel>,
) {
    match check(port, pins, dma).await {
        Ok(()) => defmt::info!("HIL E11 PASS 7E1 RTS/CTS, 9N1 and 1000000 UART IPC bytes over DMA"),
        Err(stage) => defmt::error!("HIL E11 FAIL {}", stage),
    }
}
