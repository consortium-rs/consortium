use consortium_hal_stm32mp2::{
    peripherals::{LPDMA_Channel0, TIM3},
    timer::{Ch1, Dma},
};

fn check<D: Dma<TIM3, Ch1>>() {}

fn main() {
    check::<LPDMA_Channel0>();
}
