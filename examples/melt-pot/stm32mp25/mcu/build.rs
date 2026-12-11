fn main() {
    // `csti build` generates this from the lowered remoteproc layout before
    // Cargo starts; changing the manifest must therefore relink the firmware.
    println!("cargo:rerun-if-changed=memory.x");

    // `Consortium.dma.toml` declares `[peripheral.tim3]`, so the module
    // `csti build` generates from it hands out `TIM3`; only that build runs the
    // SUP-A1 DMA check (`src/dma_check.rs`). Every other manifest leaves it out.
    println!("cargo:rustc-check-cfg=cfg(dma_check)");
    println!("cargo:rerun-if-changed=src/consortium.gen.rs");
    let generated = std::fs::read_to_string("src/consortium.gen.rs").unwrap_or_default();
    if generated.contains("pub TIM3:") {
        println!("cargo:rustc-cfg=dma_check");
    }

    println!("cargo:rustc-link-arg-bins=--nmagic");
    println!("cargo:rustc-link-arg-bins=-Tlink.x");
    println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
}
