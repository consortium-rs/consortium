//! Raw Linux bindings to Cog Core, WPE WebKit and GLib.
//!
//! Use `consortium_hmi_webkit::cog` for managed handles. Callers of the raw FFI
//! must uphold pointer lifetimes, GObject reference counts and thread affinity.
//!
//! The build script compiles vendored Cog Core sources and generates bindings
//! from the matching headers. It needs the native development packages listed
//! in the crate README.
//!
//! [Consortium guide](https://book.csti.dev/content/introduction/hmi.html)

#![allow(non_upper_case_globals)]
#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(dead_code)]
#![allow(clippy::all)]
#![cfg(target_os = "linux")]

include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
