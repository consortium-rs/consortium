//! STM32MP25: every HPDMA channel can serve every request.

use consortium_hal_stm32mp2::dma::DmaChannel;
use consortium_hal_stm32mp2::mode::Async;
use consortium_hal_stm32mp2::i2c::I2c;
use consortium_hal_stm32mp2::lptim::{Ch2, InputCapture};
use consortium_hal_stm32mp2::mode::Mode;
use consortium_hal_stm32mp2::peripherals::{HPDMA1_Channel3, HPDMA3_Channel15, I2C1, LPTIM1};

fn i2c<M: Mode>(i2c: &mut I2c<'_, I2C1, M>, dma: &mut DmaChannel<HPDMA3_Channel15, Async>) {
    let _ = i2c.write_dma(0x50, &[0], dma);
}

fn capture(
    capture: &mut InputCapture<LPTIM1, Async>,
    dma: &mut DmaChannel<HPDMA1_Channel3, Async>,
    values: &mut [u16],
) {
    drop(capture.read_dma(Ch2, dma, values));
}

fn main() {
    let _ = (i2c::<consortium_hal_stm32mp2::mode::Blocking>, capture);
}
