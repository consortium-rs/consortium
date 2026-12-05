//! Typed DMA requests: a channel that cannot serve a driver's request is a
//! compile error, not a runtime assert.

#[cfg(feature = "mimx95")]
#[test]
fn typed_dma_requests_trybuild() {
    let t = trybuild::TestCases::new();
    t.pass("tests/ui/dma/pass/*.rs");
    t.compile_fail("tests/ui/dma/fail/*.rs");
}
