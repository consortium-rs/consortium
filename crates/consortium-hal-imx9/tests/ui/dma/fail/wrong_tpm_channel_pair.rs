//! TPM1 channel 1 raises the odd-pair request, which `DMA3_CH26` cannot serve.

use consortium_hal_imx9::dma::DmaChannel;
use consortium_hal_imx9::mode::Async;
use consortium_hal_imx9::peripherals::{DMA3_CH26, TPM1};
use consortium_hal_imx9::timer::{Ch1, Pwm};

fn tpm1(pwm: &mut Pwm<'_, TPM1>, dma: &mut DmaChannel<DMA3_CH26, Async>, values: &[u32]) {
    drop(pwm.write_dma(Ch1, dma, values));
}

fn main() {
    let _ = tpm1;
}
