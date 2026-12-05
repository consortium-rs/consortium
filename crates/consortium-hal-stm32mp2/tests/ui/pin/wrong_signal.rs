use consortium_hal_stm32mp2::{
    Peri, assign_pins,
    peripherals::{PA10, USART2},
};

fn assign(owner: Peri<'static, USART2>, rx_pad: Peri<'static, PA10>) {
    let _ = assign_pins!(&owner, { TX: rx_pad });
}

fn main() {}
