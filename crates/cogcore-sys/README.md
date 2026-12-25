# cogcore-sys

Raw Linux bindings to Cog Core, WPE WebKit and GLib.

Most applications should use `consortium-hmi-webkit`. Direct FFI callers
manage object references, pointer lifetimes and GLib thread affinity.

## Native requirements

Install a C toolchain, libclang and `pkg-config` on Linux. The build probes
`wpe-webkit-2.0`, `wpe-1.0`, `gio-2.0`, `gobject-2.0`, `gmodule-2.0`,
`glib-2.0` and `libsoup-3.0`.

`build.rs` compiles the vendored Cog Core sources and runs bindgen over
`wrapper.h`. Keep those sources and headers together. A system Cog library
may omit symbols the bindings require. Run `cargo doc -p cogcore-sys --no-deps`
with the native dependencies installed.

[Guide](https://book.csti.dev/content/introduction/hmi.html)

License: Apache-2.0 AND MIT. Vendored Cog sources retain their MIT license in `vendor/LICENSE-COG`.
