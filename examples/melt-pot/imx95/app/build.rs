// SPDX-License-Identifier: Apache-2.0

fn main() {
    let config = consortium_builder::build_script::configure();
    // `csti build` injects the PocketJS bundle path only for a manifest with
    // `[hmi] engine = "pocket"` (`Consortium.hmi.toml`); only that build runs
    // the HMI (`src/hmi.rs`). Every other manifest leaves it out.
    println!("cargo:rustc-check-cfg=cfg(hmi_pocket)");
    if config.has_env("CONSORTIUM_HMI_POCKET_BUNDLE") {
        println!("cargo:rustc-cfg=hmi_pocket");
    }

    // Likewise the `[tee]` UUID, injected only for a manifest with a TA
    // (`Consortium.tee.toml`); only that build runs the client (`src/tee.rs`).
    println!("cargo:rustc-check-cfg=cfg(tee_client)");
    if config.has_env("CONSORTIUM_TEE_UUID") {
        println!("cargo:rustc-cfg=tee_client");
    }
}
