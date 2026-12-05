use consortium_hal_stm32mp2::{
    Peri, assign_pins,
    peripherals::{PA4, USART2},
};

fn assign(owner: Peri<'static, USART2>, pad: Peri<'static, PA4>) {
    let _ = assign_pins!(&owner, { TX: pad });
    let _ = assign_pins!(&owner, { TX: pad });
}

fn main() {}
