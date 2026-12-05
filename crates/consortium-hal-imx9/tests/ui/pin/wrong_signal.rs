use consortium_hal_imx9::{
    Peri, assign_pins,
    peripherals::{LPUART2, UART2_RXD},
};

fn assign(owner: Peri<'static, LPUART2>, rx_pad: Peri<'static, UART2_RXD>) {
    let _ = assign_pins!(&owner, { TX: rx_pad });
}

fn main() {}
