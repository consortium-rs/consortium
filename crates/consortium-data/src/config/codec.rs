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

#[derive(
    Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash, Default,
)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    /// Use `consortium_core::codec::PostcardCodec` for encoding/decoding messages.
    #[default]
    Postcard,
    /// Use `consortium_core::codec::ProstCodec` for encoding/decoding messages.
    Prost,
    /// Use `consortium_core::codec::RkyvCodec` for zero-copy encoding/decoding of messages.
    Rkyv,
}
