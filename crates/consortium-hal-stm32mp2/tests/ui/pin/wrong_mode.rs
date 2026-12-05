use consortium_hal_stm32mp2::gpio::{Assigned, InputMode, Output};

fn output(pin: Assigned<'_, InputMode>) {
    let _ = Output::new(pin);
}

fn main() {}
