//! Typed DMA requests: a peripheral with no request for the operation is a
//! compile error, not a runtime error.

#[cfg(feature = "stm32mp25x")]
#[test]
fn typed_dma_requests_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/dma/pass/*.rs");
    t.compile_fail("tests/ui/dma/fail/*.rs");
}
