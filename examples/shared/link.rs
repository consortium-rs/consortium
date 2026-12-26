// SPDX-License-Identifier: Apache-2.0

/// Keep the linker scripts in order even when Taplo sorts TOML arrays.
pub fn firmware() {
    for arg in ["--nmagic", "-Tlink.x", "-Tdefmt.x"] {
        println!("cargo::rustc-link-arg-bins={arg}");
    }
}
