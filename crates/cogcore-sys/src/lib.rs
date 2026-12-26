// Copyright 2026 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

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
