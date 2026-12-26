// SPDX-License-Identifier: Apache-2.0

mod link;

fn main() {
    // Shared modules also reference features exclusive to other projects.
    println!(
        r#"cargo::rustc-check-cfg=cfg(feature, values("imx9", "stm32mp2", "systick", "refusal", "wired"))"#
    );
    consortium_builder::build_script::configure();
    link::firmware();
}
