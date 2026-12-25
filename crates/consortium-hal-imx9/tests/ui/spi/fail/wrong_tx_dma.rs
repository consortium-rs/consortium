use consortium_hal_imx9::{
    dma::DmaChannel,
    mode::Async,
    peripherals::{DMA3_CH12, DMA3_CH17, LPSPI1},
    spi::Spi,
};

async fn transfer(
    spi: &mut Spi<'_, Async, u16>,
    tx: &mut DmaChannel<'_, DMA3_CH12, Async>,
    rx: &mut DmaChannel<'_, DMA3_CH17, Async>,
) {
    let _ = unsafe {
        spi.transfer_dma::<LPSPI1, _, _>(tx, rx, &mut [0], &[0])
            .await
    };
}

fn main() {}
