use consortium_hal_stm32mp2::{
    dma::DmaChannel,
    mode::Async,
    peripherals::{HPDMA1_Channel0, LPDMA_Channel0, SPI1},
    spi::Spi,
};

async fn transfer(
    spi: &mut Spi<'_, Async, u16>,
    tx: &mut DmaChannel<'_, LPDMA_Channel0, Async>,
    rx: &mut DmaChannel<'_, HPDMA1_Channel0, Async>,
) {
    let _ = unsafe { spi.transfer_dma::<SPI1, _, _>(tx, rx, &mut [0], &[0]).await };
}

fn main() {}
