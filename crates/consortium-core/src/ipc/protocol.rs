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

//! [`Protocol`] — what one endpoint sends, receives, and encodes them with.

use crate::codec::CodecFor;

/// The message contract of one bidirectional endpoint: what it sends, what it
/// receives, and the codec family for both.
///
/// A [`Transceiver`](crate::ipc::Transceiver) is generic over a `Protocol` and a
/// [`Split`](crate::Split) transport rather than over the two message types, the two
/// transport halves, and the codec separately. Implement it on a zero-sized marker,
/// one per endpoint; the two ends of a link implement mirrored protocols (one's `Tx`
/// is the other's `Rx`) over the same codec:
///
/// ```rust,ignore
/// use consortium_core::codec::PostcardCodec;
/// use consortium_core::ipc::Protocol;
///
/// struct Controller;
///
/// impl Protocol for Controller {
///     type Tx = Command;
///     type Rx = Telemetry;
///     type Codec = PostcardCodec;
/// }
/// ```
pub trait Protocol {
    /// The message this endpoint sends.
    type Tx;
    /// The message this endpoint receives.
    type Rx;
    /// The serialization family for both directions.
    type Codec: CodecFor<Self::Tx> + CodecFor<Self::Rx>;
}
