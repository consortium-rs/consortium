//! LPTIM5 raises no input-capture DMA request, so no channel can serve one.

use consortium_hal_stm32mp2::dma::DmaChannel;
use consortium_hal_stm32mp2::mode::Async;
use consortium_hal_stm32mp2::lptim::{Ch1, InputCapture};
use consortium_hal_stm32mp2::peripherals::{HPDMA1_Channel0, LPTIM5};

fn capture(
    capture: &mut InputCapture<LPTIM5, Async>,
    dma: &mut DmaChannel<HPDMA1_Channel0, Async>,
    values: &mut [u16],
) {
    drop(capture.read_dma(Ch1, dma, values));
}

fn main() {
    let _ = capture;
}
