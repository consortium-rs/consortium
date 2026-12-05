//! Typed interrupt bindings: an async driver without a binding for its own
//! line, or an async call on a blocking driver, is a compile error.

#[cfg(all(feature = "stm32mp25x", feature = "i2c"))]
#[test]
fn typed_interrupts_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/interrupt/pass/*.rs");
    t.compile_fail("tests/ui/interrupt/fail/*.rs");
}

#[cfg(all(feature = "stm32mp25x", feature = "uart"))]
#[test]
fn uart_typed_interrupts_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/uart/pass/*.rs");
    t.compile_fail("tests/ui/uart/fail/*.rs");
}

#[cfg(all(feature = "stm32mp25x", feature = "spi"))]
#[test]
fn spi_typed_interrupts_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/spi/pass/*.rs");
    t.compile_fail("tests/ui/spi/fail/*.rs");
}
