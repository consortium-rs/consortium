//! A generated line list whose type disagrees with its number fails the
//! compile-time check in `impl_signals!`.

include!("../../../support/mini_hal.rs");

mod wrong {
    use consortium_hal::line::Line;

    consortium_hal::impl_signals!(crate, i2c, LPI2C3, { irq: Line::Nvic(99) => LPI2C1 });
}

fn main() {}
