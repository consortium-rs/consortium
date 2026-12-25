// SPDX-License-Identifier: Apache-2.0

use core::future::{Future, poll_fn};
use core::mem::MaybeUninit;
use core::pin::pin;
use core::task::Poll;

use consortium_hal_stm32mp2::{
    Assigned,
    dma::DmaChannel,
    i2c::{self, Address, Command, I2c, I2cTarget},
    mode::Async,
    peripherals::{HPDMA3_Channel0, HPDMA3_Channel1, I2C1, I2C3, SPI1},
    spi::{self, Spi},
};
use embassy_time::{Duration, with_timeout};
use embedded_hal_async::i2c::I2c as _;

const TIMEOUT: Duration = Duration::from_millis(100);
const ADDRESS: u8 = 0x52;
const TEN_BIT_ADDRESS: u16 = 0x252;
const OUT: [u8; 32] = *b"consortium i2c dma board test...";

#[repr(C, align(4))]
struct Scratch {
    spi8: ([u8; 4], [u8; 4]),
    spi16: ([u16; 4], [u16; 4]),
    spi32: ([u32; 4], [u32; 4]),
    i2c: ([u8; 32], [u8; 32]),
}

pub async fn run(
    mut spi: Assigned<'_, SPI1>,
    controller: Assigned<'_, I2C1>,
    mut target: Assigned<'_, I2C3>,
    tx: Assigned<'_, HPDMA3_Channel0>,
    rx: Assigned<'_, HPDMA3_Channel1>,
) {
    let (Ok(mut tx), Ok(mut rx)) = (
        DmaChannel::new(tx, crate::Irqs),
        DmaChannel::new(rx, crate::Irqs),
    ) else {
        defmt::error!("HIL E12 FAIL HPDMA channel claim");
        defmt::error!("HIL E13 FAIL HPDMA channel claim");
        return;
    };

    // SAFETY: The board manifest reserves this DMA-visible SRAM. The run
    // owns its tail past the descriptor and the two IPC message slots.
    let memory = unsafe { &mut *(0x2006_7800 as *mut MaybeUninit<Scratch>) }.write(Scratch {
        spi8: ([0x81, 0x2a, 0xf0, 0x55], [0; 4]),
        spi16: ([0x8101, 0x2a02, 0xf003, 0x5504], [0; 4]),
        spi32: ([0x8101_8421, 0x2a02_1234, 0xf003_cafe, 0x5504_7396], [0; 4]),
        i2c: (OUT, [0; 32]),
    });

    let spi_result = async {
        spi_loopback(spi.reborrow(), &mut tx, &mut rx, &mut memory.spi8).await?;
        spi_loopback(spi.reborrow(), &mut tx, &mut rx, &mut memory.spi16).await?;
        spi_loopback(spi, &mut tx, &mut rx, &mut memory.spi32).await
    };
    match with_timeout(TIMEOUT, spi_result).await {
        Ok(Ok(())) => defmt::info!("HIL E12 PASS SPI 8/16/32-bit DMA loopback"),
        Ok(Err(reason)) => defmt::error!("HIL E12 FAIL {}", reason),
        Err(_) => defmt::error!("HIL E12 FAIL timeout"),
    }

    let i2c_result = async {
        let mut controller = I2c::new(controller, crate::Irqs, i2c::Config::default())
            .map_err(|_| "I2C controller setup")?;
        {
            let mut target = I2cTarget::new(
                target.reborrow(),
                crate::Irqs,
                Address::Seven(ADDRESS),
                false,
            )
            .map_err(|_| "seven-bit target setup")?;
            let (write, read) = &mut memory.i2c;
            let request = async {
                // SAFETY: The scratch storage is DMA-coherent and the
                // timeout drops the future before either buffer is reused.
                unsafe {
                    controller
                        .write_read_dma_async(
                            Address::Seven(ADDRESS),
                            write,
                            read,
                            &mut tx,
                            &mut rx,
                        )
                        .await
                }
                .map_err(|_| "seven-bit DMA transaction")?;
                if *read != OUT {
                    return Err("seven-bit DMA readback");
                }
                Ok(())
            };
            both(request, echo(&mut target, true)).await?;
        }
        let mut target = I2cTarget::new(target, crate::Irqs, Address::Ten(TEN_BIT_ADDRESS), false)
            .map_err(|_| "ten-bit target setup")?;
        let request = async {
            let mut output = [0; OUT.len()];
            controller
                .read(TEN_BIT_ADDRESS, &mut output)
                .await
                .map_err(|_| "ten-bit controller read")?;
            if output != OUT {
                return Err("ten-bit readback");
            }
            Ok(())
        };
        both(request, echo(&mut target, false)).await
    };
    match with_timeout(TIMEOUT, i2c_result).await {
        Ok(Ok(())) => defmt::info!("HIL E13 PASS I2C DMA and ten-bit target read"),
        Ok(Err(reason)) => defmt::error!("HIL E13 FAIL {}", reason),
        Err(_) => defmt::error!("HIL E13 FAIL timeout"),
    }
}

async fn spi_loopback<W: spi::Word + PartialEq>(
    peri: Assigned<'_, SPI1>,
    tx: &mut DmaChannel<'_, HPDMA3_Channel0, Async>,
    rx: &mut DmaChannel<'_, HPDMA3_Channel1, Async>,
    buffers: &mut ([W; 4], [W; 4]),
) -> Result<(), &'static str> {
    let mut spi = Spi::new_word(peri, crate::Irqs, spi::Config::default())
        .map_err(|_| "SPI controller setup")?;
    let (sent, received) = buffers;
    // SAFETY: Buffers are in the reserved coherent SRAM and the timeout drops
    // the future before either DMA channel or buffer is reused.
    unsafe { spi.transfer_dma::<SPI1, _, _>(tx, rx, received, sent).await }
        .map_err(|_| "SPI DMA transfer")?;
    if received != sent {
        return Err("SPI DMA readback");
    }
    Ok(())
}

async fn echo(target: &mut I2cTarget<'_>, expect_write: bool) -> Result<(), &'static str> {
    let mut checked_write = !expect_write;
    loop {
        let command = target.listen().await.map_err(|_| "target listen")?;
        match command {
            Command::Write => {
                let mut data = [0; OUT.len()];
                let len = target
                    .respond_to_write(&mut data)
                    .await
                    .map_err(|_| "target RX")?;
                if expect_write {
                    if data != OUT || len != OUT.len() {
                        return Err("target RX mismatch");
                    }
                    checked_write = true;
                } else if len != 0 {
                    return Err("unexpected ten-bit write");
                }
            }
            Command::Read if checked_write => {
                target
                    .respond_to_read(&OUT)
                    .await
                    .map_err(|_| "target TX")?;
                return Ok(());
            }
            _ => return Err("unexpected target command"),
        }
    }
}

/// Poll both bus participants and return the first failure.
async fn both(
    controller: impl Future<Output = Result<(), &'static str>>,
    target: impl Future<Output = Result<(), &'static str>>,
) -> Result<(), &'static str> {
    let mut controller = pin!(controller);
    let mut target = pin!(target);
    let mut controller_done = false;
    let mut target_done = false;
    poll_fn(|cx| {
        if !controller_done && let Poll::Ready(result) = controller.as_mut().poll(cx) {
            result?;
            controller_done = true;
        }
        if !target_done && let Poll::Ready(result) = target.as_mut().poll(cx) {
            result?;
            target_done = true;
        }
        if controller_done && target_done {
            Poll::Ready(Ok(()))
        } else {
            Poll::Pending
        }
    })
    .await
}
