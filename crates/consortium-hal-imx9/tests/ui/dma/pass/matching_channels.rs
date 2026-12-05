//! i.MX 95: eDMA3 requests on their fixed channel, and a later TPM on any
//! eDMA5 channel.

use consortium_hal_imx9::adc::{Adc, DmaTrigger};
use consortium_hal_imx9::dma::DmaChannel;
use consortium_hal_imx9::mode::Async;
use consortium_hal_imx9::peripherals::{ADC, DMA3_CH7, DMA3_CH26, DMA3_CH27, EDMA5_2_CH4, TPM3};
use consortium_hal_imx9::timer::{Ch0, Ch1, Ch2, Pwm};

fn adc(adc: &mut Adc<ADC, Async>, dma: &mut DmaChannel<DMA3_CH7, Async>, samples: &mut [u16]) {
    let _ = adc.read_dma(dma, 0, samples, DmaTrigger::SoftwareContinuous);
}

fn tpm1(
    pwm: &mut Pwm<'_, consortium_hal_imx9::peripherals::TPM1>,
    even: &mut DmaChannel<DMA3_CH26, Async>,
    odd: &mut DmaChannel<DMA3_CH27, Async>,
    values: &[u32],
) {
    // Channels 0 and 2 share one request, 1 and 3 the other.
    drop(pwm.write_dma(Ch0, even, values));
    drop(pwm.write_dma(Ch2, even, values));
    drop(pwm.write_dma(Ch1, odd, values));
}

fn tpm3(pwm: &mut Pwm<'_, TPM3>, dma: &mut DmaChannel<EDMA5_2_CH4, Async>, values: &[u32]) {
    drop(pwm.write_dma(Ch0, dma, values));
}

fn main() {
    let _ = (adc, tpm1, tpm3);
}
