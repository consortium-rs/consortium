// Copyright 2026-2027 Ethan Wu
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
#![cfg_attr(not(any(feature = "std", test)), no_std)]

//! Shared input events and a command bridge for Consortium user interfaces.
//!
//! [`input`] defines logical coordinates, IPC-safe events and a pull-based
//! input source. Disable defaults for `no_std` firmware.
//!
//! The default `std` feature adds `Bridge`. Register handlers with `handle`
//! or `handle_async`. The backend must poll the response future to run the
//! handler and correlate its result with the request ID.
//!
//! ```
//! # #[cfg(feature = "std")]
//! # {
//! use consortium_hmi::Bridge;
//! let mut bridge = Bridge::new();
//! bridge.handle("ping", |_| r#""pong""#.to_owned());
//! let request = bridge.dispatch(r#"{"id":1,"cmd":"ping","payload":null}"#).unwrap();
//! assert_eq!(request.id, 1);
//! # }
//! ```
//!
//! [Consortium guide](https://book.csti.dev/content/reference/expansion/index.html#user-interfaces)

#[cfg(feature = "std")]
pub mod bridge;
pub mod input;

#[cfg(feature = "std")]
pub use bridge::{Bridge, Dispatch, DispatchError, ResponseFuture};
