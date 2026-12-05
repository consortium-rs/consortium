//! eDMA3 routing is fixed: request n is served only by `DMA3_CH<n>`.

use consortium_hal_imx9::adc::{Adc, DmaTrigger};
use consortium_hal_imx9::dma::DmaChannel;
use consortium_hal_imx9::mode::Async;
use consortium_hal_imx9::peripherals::{ADC, DMA3_CH0};

fn adc(adc: &mut Adc<ADC, Async>, dma: &mut DmaChannel<DMA3_CH0, Async>, samples: &mut [u16]) {
    let _ = adc.read_dma(dma, 0, samples, DmaTrigger::SoftwareContinuous);
}

fn main() {
    let _ = adc;
}
