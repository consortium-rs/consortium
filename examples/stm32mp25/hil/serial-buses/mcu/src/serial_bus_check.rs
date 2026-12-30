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
    pac::peripherals::{gpio::GPIO, i2c::I2C},
    peripherals::{HPDMA3_Channel0, HPDMA3_Channel1, I2C2, I2C8, SPI6},
    spi::{self, Spi},
};
use embassy_time::{Duration, Timer, with_timeout};
use embedded_hal_async::{i2c::I2c as _, spi::SpiBus as _};

const TIMEOUT: Duration = Duration::from_millis(100);
const ADDRESS: u8 = 0x52;
const TEN_BIT_ADDRESS: u16 = 0x252;
const OUT: [u8; 32] = *b"consortium i2c dma board test...";

#[repr(C, align(4))]
struct Scratch {
    spi8: ([u8; 4], [u8; 4]),
    spi16: ([u16; 4], [u16; 4]),
    i2c: ([u8; 32], [u8; 32]),
}

pub async fn run(
    mut spi: Assigned<'_, SPI6>,
    controller: Assigned<'_, I2C2>,
    mut target: Assigned<'_, I2C8>,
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
        i2c: (OUT, [0; 32]),
    });

    let spi_result = async {
        check_spi_jumper()?;
        spi_loopback(spi.reborrow(), &mut tx, &mut rx, &mut memory.spi8).await?;
        // SPI6 is a partial instance on MP257 and supports up to 16 bits.
        spi_loopback(spi, &mut tx, &mut rx, &mut memory.spi16).await
    };
    match with_timeout(TIMEOUT, spi_result).await {
        Ok(Ok(())) => defmt::info!("HIL E12 PASS SPI 8/16-bit DMA loopback"),
        Ok(Err(reason)) => defmt::error!("HIL E12 FAIL {}", reason),
        Err(_) => defmt::error!("HIL E12 FAIL timeout"),
    }

    let i2c_result = async {
        check_i2c_jumpers()?;
        detach_default_scl();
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
            traced("seven-bit", both(request, echo(&mut target, true))).await?;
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
        traced("ten-bit", both(request, echo(&mut target, false))).await
    };
    match with_timeout(TIMEOUT, i2c_result).await {
        Ok(Ok(())) => defmt::info!("HIL E13 PASS I2C DMA and ten-bit target read"),
        Ok(Err(reason)) => defmt::error!("HIL E13 FAIL {}", reason),
        Err(_) => defmt::error!("HIL E13 FAIL timeout"),
    }
}

/// Drive MOSI (PC7) by hand and read MISO (PC4), to tell a missing jumper from an SPI
/// fault. MISO is pulled the other way each time, so an open pin reads wrong.
fn check_spi_jumper() -> Result<(), &'static str> {
    const MISO: u32 = 4;
    const MOSI: u32 = 7;
    // SAFETY: This is GPIOC, whose clock `init` enabled for these two pads. The SPI
    // assignment owns both and no SPI driver exists yet.
    let port = unsafe { GPIO::from_ptr(0x4426_0000 as *mut ()) };
    let fields = |word: u32, miso: u32, mosi: u32| {
        word & !(3 << (2 * MISO) | 3 << (2 * MOSI)) | miso << (2 * MISO) | mosi << (2 * MOSI)
    };
    let mode = port.MODER().read().0;
    let pull = port.PUPDR().read().0;
    if fields(mode, 2, 2) != mode {
        defmt::error!("GPIOC MODER {=u32:#x}, expected AF on pins 4 and 7", mode);
        return Err("SPI pads were not configured");
    }
    let mut linked = true;
    cortex_m::interrupt::free(|_| {
        port.MODER().modify(|w| w.0 = fields(w.0, 0, 1));
        for high in [true, false] {
            port.PUPDR()
                .modify(|w| w.0 = fields(w.0, if high { 2 } else { 1 }, 0));
            port.BSRR()
                .write(|w| w.0 = 1 << (MOSI + if high { 0 } else { 16 }));
            cortex_m::asm::delay(4_000);
            linked &= (port.IDR().read().0 >> MISO & 1 == 1) == high;
        }
        port.PUPDR().modify(|w| w.0 = pull);
        port.MODER().modify(|w| w.0 = mode);
    });
    if linked {
        Ok(())
    } else {
        Err("no link from CN5 pin 19 to pin 21")
    }
}

/// Pull each I2C2 line low by hand and watch the I2C8 line it is wired to. The clock uses
/// pin 40 (PB5), which has no pull-up of its own, so it idles high only through the wire.
fn check_i2c_jumpers() -> Result<(), &'static str> {
    // SAFETY: These are GPIOB, GPIOF and GPIOZ, whose clocks `init` enabled for the four
    // I2C pads. The I2C assignments own the pads and no I2C driver exists yet.
    let [b, f, z] = [0x4425_0000, 0x4429_0000, 0x4620_0000]
        .map(|base: usize| unsafe { GPIO::from_ptr(base as *mut ()) });
    let high = |port: GPIO, pin: u32| port.IDR().read().0 >> pin & 1 == 1;
    let linked = |port: GPIO, pin: u32, peer: u32| {
        cortex_m::interrupt::free(|_| {
            let mode = port.MODER().read().0;
            let pull = port.PUPDR().read().0;
            let field = 3 << (2 * pin);
            // The pads are open-drain: set releases the line, reset pulls it low.
            port.BSRR().write(|w| w.0 = 1 << pin);
            port.PUPDR().modify(|w| w.0 = w.0 & !field | 2 << (2 * pin));
            port.MODER().modify(|w| w.0 = w.0 & !field | 1 << (2 * pin));
            cortex_m::asm::delay(4_000);
            let released = high(port, pin) && high(z, peer);
            port.BSRR().write(|w| w.0 = 1 << (pin + 16));
            cortex_m::asm::delay(4_000);
            let pulled = !high(port, pin) && !high(z, peer);
            port.BSRR().write(|w| w.0 = 1 << pin);
            port.PUPDR().modify(|w| w.0 = pull);
            port.MODER().modify(|w| w.0 = mode);
            cortex_m::asm::delay(4_000);
            released && pulled
        })
    };
    if !linked(b, 5, 4) {
        return Err("no link from CN5 pin 40 to pin 5");
    }
    if !linked(f, 0, 3) {
        return Err("no link from CN5 pin 27 to pin 3");
    }
    Ok(())
}

/// Take PF2 (CN5 pin 28), I2C2's default clock pad, off the bus. The boot loader can leave
/// it on the I2C2 function, and a second pad on that input can hold the clock low.
fn detach_default_scl() {
    const PIN: usize = 2;
    // SAFETY: This is GPIOF, whose clock `init` enabled for PF0. No one uses PF2: the
    // manifest does not claim it and the bench device tree disables Linux's I2C2.
    let port = unsafe { GPIO::from_ptr(0x4429_0000 as *mut ()) };
    let mode = port.MODER().read().0 >> (2 * PIN) & 3;
    let function = port.AFR(0).read() >> (4 * PIN) & 15;
    defmt::info!(
        "PF2 was in mode {} with AF{}, level {}",
        mode,
        function,
        port.IDR().read().0 >> PIN & 1
    );
    cortex_m::interrupt::free(|_| {
        port.MODER().modify(|w| w.0 |= 3 << (2 * PIN));
    });
    cortex_m::asm::delay(4_000);
}

/// Run one transfer and print both controllers once if it stalls.
async fn traced(
    stage: &'static str,
    transfer: impl Future<Output = Result<(), &'static str>>,
) -> Result<(), &'static str> {
    let mut transfer = pin!(transfer);
    let mut stalled = pin!(Timer::after(TIMEOUT / 4));
    let mut printed = false;
    poll_fn(|cx| {
        let result = transfer.as_mut().poll(cx);
        if result.is_pending() && !printed && stalled.as_mut().poll(cx).is_ready() {
            printed = true;
            for (name, base) in [("I2C2", 0x4013_0000_usize), ("I2C8", 0x4604_0000)] {
                // SAFETY: Both drivers are live, so the blocks are clocked. Reading these
                // registers has no side effects.
                let regs = unsafe { I2C::from_ptr(base as *mut ()) };
                defmt::error!(
                    "{} stalled: {} CR1={=u32:#x} CR2={=u32:#x} ISR={=u32:#x} TIMINGR={=u32:#x}",
                    stage,
                    name,
                    regs.CR1().read().0,
                    regs.CR2().read().0,
                    regs.ISR().read().0,
                    regs.TIMINGR().read().0
                );
            }
            defmt::error!(
                "I2C2 kernel {} Hz, I2C8 kernel {} Hz",
                I2C2::frequency(),
                I2C8::frequency()
            );
        }
        result
    })
    .await
}

async fn spi_loopback<W: spi::Word + PartialEq + Default + defmt::Format>(
    peri: Assigned<'_, SPI6>,
    tx: &mut DmaChannel<'_, HPDMA3_Channel0, Async>,
    rx: &mut DmaChannel<'_, HPDMA3_Channel1, Async>,
    buffers: &mut ([W; 4], [W; 4]),
) -> Result<(), &'static str> {
    let mut spi = Spi::new_word(peri, crate::Irqs, spi::Config::default())
        .map_err(|_| "SPI controller setup")?;
    let (sent, received) = buffers;
    let mut by_cpu = [W::default(); 4];
    spi.transfer(&mut by_cpu, sent)
        .await
        .map_err(|_| "SPI transfer without DMA")?;
    if by_cpu != *sent {
        defmt::error!("without DMA sent {} received {}", sent, by_cpu);
        return Err("SPI readback without DMA");
    }
    // SAFETY: Buffers are in the reserved coherent SRAM and the timeout drops
    // the future before either DMA channel or buffer is reused.
    unsafe { spi.transfer_dma::<SPI6, _, _>(tx, rx, received, sent).await }
        .map_err(|_| "SPI DMA transfer")?;
    if received != sent {
        defmt::error!("with DMA sent {} received {}", sent, received);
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
