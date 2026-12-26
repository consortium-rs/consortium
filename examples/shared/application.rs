// SPDX-License-Identifier: Apache-2.0

fn main() {
    // Shared modules also reference features exclusive to other projects.
    println!(r#"cargo::rustc-check-cfg=cfg(feature, values("hmi", "tee"))"#);
    consortium_builder::build_script::configure();
}
