use consortium_hal_imx9::gpio::{Assigned, InputMode, Output};

fn output(pin: Assigned<'_, InputMode>) {
    let _ = Output::new(pin);
}

fn main() {}
