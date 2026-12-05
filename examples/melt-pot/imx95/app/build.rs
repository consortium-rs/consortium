// SPDX-License-Identifier: Apache-2.0

fn main() {
    // `csti build` injects the PocketJS bundle path only for a manifest with
    // `[hmi] engine = "pocket"` (`Consortium.hmi.toml`); only that build runs
    // the HMI (`src/hmi.rs`). Every other manifest leaves it out.
    println!("cargo:rustc-check-cfg=cfg(hmi_pocket)");
    println!("cargo:rerun-if-env-changed=CONSORTIUM_HMI_POCKET_BUNDLE");
    if std::env::var_os("CONSORTIUM_HMI_POCKET_BUNDLE").is_some() {
        println!("cargo:rustc-cfg=hmi_pocket");
    }

    // Likewise the `[tee]` UUID, injected only for a manifest with a TA
    // (`Consortium.tee.toml`); only that build runs the client (`src/tee.rs`).
    println!("cargo:rustc-check-cfg=cfg(tee_client)");
    println!("cargo:rerun-if-env-changed=CONSORTIUM_TEE_UUID");
    if std::env::var_os("CONSORTIUM_TEE_UUID").is_some() {
        println!("cargo:rustc-cfg=tee_client");
    }
}
