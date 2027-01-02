#![allow(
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

    clippy::multiple_unsafe_ops_per_block,
    clippy::undocumented_unsafe_blocks
)]

mod common;

#[path = "async_tokio/codec_support.rs"]
mod codec_support;
#[path = "async_tokio/transport_support.rs"]
mod transport_support;

#[path = "async_tokio/ack.rs"]
mod ack;
#[path = "async_tokio/codec_round_trip.rs"]
mod codec_round_trip;
#[path = "async_tokio/connect.rs"]
mod connect;
#[path = "async_tokio/end_to_end.rs"]
mod end_to_end;
#[path = "async_tokio/endpoint.rs"]
mod endpoint;
#[path = "async_tokio/postcard_channel.rs"]
mod postcard_channel;
#[path = "async_tokio/recv.rs"]
mod recv;
#[path = "async_tokio/rkyv_channel.rs"]
mod rkyv_channel;
#[path = "async_tokio/send.rs"]
mod send;
#[path = "async_tokio/split.rs"]
mod split;
#[path = "async_tokio/try_transport.rs"]
mod try_transport;

#[path = "common/sessions.rs"]
mod sessions;
