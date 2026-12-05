use consortium_hal_imx9::{
    Peri, assign_pins,
    peripherals::{LPUART2, UART2_TXD},
};

fn assign(owner: Peri<'static, LPUART2>, pad: Peri<'static, UART2_TXD>) {
    let _ = assign_pins!(&owner, { TX: pad });
    let _ = assign_pins!(&owner, { TX: pad });
}

fn main() {}
