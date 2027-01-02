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

//! Wire identity is structural, recursive and independent of host word size.
#![allow(dead_code)]
use consortium_core::ipc::{IpcSafe, Schema};

#[derive(IpcSafe)]
struct Sample {
    temperature: u16,
    pressure: u16,
}
#[derive(IpcSafe)]
struct Reordered {
    pressure: u16,
    temperature: u16,
}
#[derive(IpcSafe)]
enum Payload<T> {
    Empty,
    Data([T; 2]),
}
#[derive(IpcSafe)]
enum Changed<T> {
    Idle,
    Data([T; 2]),
}

#[test]
fn schema_tracks_names_order_and_nested_types() {
    assert_ne!(Payload::<Sample>::SCHEMA, Payload::<Reordered>::SCHEMA);
    assert_ne!(Payload::<u16>::SCHEMA, Changed::<u16>::SCHEMA);
    assert_ne!(Payload::<u16>::SCHEMA, Payload::<i16>::SCHEMA);
    assert_ne!(<[u8; 3]>::SCHEMA, <[u8; 4]>::SCHEMA);
    assert_ne!(<(u8, u16)>::SCHEMA, <(u16, u8)>::SCHEMA);
}

/// The same shape through `derive(Schema)`, as a `prost` message would take it.
#[derive(Schema)]
struct SampleSchemaOnly {
    temperature: u16,
    pressure: u16,
}
#[derive(Schema)]
struct Optional {
    reading: Option<Sample>,
}

#[test]
fn schema_derive_matches_ipc_safe_and_covers_non_ipc_safe_fields() {
    assert_eq!(Sample::SCHEMA, SampleSchemaOnly::SCHEMA);
    assert_ne!(<Option<u16>>::SCHEMA, u16::SCHEMA);
    assert_ne!(Optional::SCHEMA, Sample::SCHEMA);
}

#[cfg(feature = "alloc")]
#[test]
fn heap_fields_have_schemas() {
    #[derive(Schema)]
    struct Named {
        name: String,
        samples: Vec<u16>,
    }
    #[derive(Schema)]
    struct Renamed {
        label: String,
        samples: Vec<u16>,
    }
    assert_ne!(Named::SCHEMA, Renamed::SCHEMA);
    assert_ne!(<Vec<u16>>::SCHEMA, <Vec<i16>>::SCHEMA);
}
