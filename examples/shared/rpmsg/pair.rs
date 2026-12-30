// SPDX-License-Identifier: Apache-2.0

#[path = "../link.rs"]
mod link;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("none") {
        link::firmware();
    }
    consortium_builder::build_script::configure();
    println!(
        r#"cargo::rustc-check-cfg=cfg(hil, values("memory", "pair", "debug", "tty", "openamp"))"#
    );
    println!(r#"cargo::rustc-cfg=hil="pair""#);
    // The same exchange with the controller logging to a memory ring.
    println!("cargo::rustc-check-cfg=cfg(trace)");
    if env!("CARGO_PKG_NAME").contains("-trace-") {
        println!("cargo::rustc-cfg=trace");
    }
}
