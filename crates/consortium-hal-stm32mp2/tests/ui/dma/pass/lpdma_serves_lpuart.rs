use consortium_hal_stm32mp2::{
    bind_interrupts,
    dma::{DmaChannel, Instance, InterruptHandler},
    mode::Async,
    peripherals::{LPDMA_Channel0, LPUART1},
    uart::TxDma,
};

bind_interrupts!(struct Irqs {
    LPDMA_Channel0 => InterruptHandler<LPDMA_Channel0>;
});

fn check(
    channel: consortium_hal_stm32mp2::Assigned<'static, LPDMA_Channel0>,
) -> DmaChannel<'static, LPDMA_Channel0, Async> {
    assert!(LPDMA_Channel0::LOW_POWER);
    assert_eq!(<LPDMA_Channel0 as TxDma<LPUART1>>::REQUEST.raw(), 1);
    DmaChannel::new(channel, Irqs).unwrap()
}

fn main() {
    let _ = check;
}
