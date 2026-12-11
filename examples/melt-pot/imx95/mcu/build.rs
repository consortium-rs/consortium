fn main() {
    // `csti build` generates this from the lowered remoteproc layout before
    // Cargo starts; changing the manifest must therefore relink the firmware.
    println!("cargo:rerun-if-changed=memory.x");

    // `Consortium.dma.toml` declares `[peripheral.lpuart3]`, so the module
    // `csti build` generates from it hands out `LPUART3`; only that build runs the
    // SUP-A1 DMA check (`src/dma_check.rs`) and the SUP-A3 IRQSTEER check
    // (`src/irq_check.rs`). Every other manifest leaves them out.
    println!("cargo:rustc-check-cfg=cfg(dma_check)");
    println!("cargo:rerun-if-changed=src/consortium.gen.rs");
    let generated = std::fs::read_to_string("src/consortium.gen.rs").unwrap_or_default();
    if generated.contains("pub LPUART3:") {
        println!("cargo:rustc-cfg=dma_check");
    }
}
