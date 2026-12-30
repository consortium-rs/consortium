// SPDX-License-Identifier: Apache-2.0

#[path = "../link.rs"]
mod link;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("none") {
        link::firmware();
    }
    consortium_builder::build_script::configure();
    let mode = env!("CARGO_PKG_NAME").rsplit('-').nth(1).unwrap();
    assert!(matches!(mode, "tty" | "openamp" | "debug"));
    println!("cargo::rustc-check-cfg=cfg(trace)");
    println!(
        r#"cargo::rustc-check-cfg=cfg(hil, values("memory", "pair", "debug", "tty", "openamp"))"#
    );
    println!(r#"cargo::rustc-cfg=hil="{mode}""#);
}
