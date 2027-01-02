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

use super::descriptor::DescState;
use consortium_core::descriptor::DescriptorHeaderError;
use consortium_core::ipc::Doorbell;
#[cfg(all(feature = "std", target_os = "linux"))]
use uio::UioError;

#[derive(Debug, thiserror::Error)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum DescriptorError {
    #[error("schema mismatch: expected {expected:#x}, peer published {actual:#x}")]
    SchemaMismatch { expected: u64, actual: u64 },
    #[error(transparent)]
    Header(#[from] DescriptorHeaderError),
    #[error("descriptor not ready: state is {0:?}")]
    NotReady(DescState),
    #[error("invalid channel count: expected {expected}, got {actual}")]
    InvalidChannelCount { expected: usize, actual: usize },
    #[error("invalid channel {index}: {reason}")]
    InvalidChannel { index: usize, reason: &'static str },
    #[error(
        "channel {index} acknowledgement capability mismatch: this side expected {expected}, peer published {actual}"
    )]
    AckMismatch {
        index: usize,
        expected: bool,
        actual: bool,
    },
}

#[derive(Debug, thiserror::Error, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error<D: Doorbell> {
    #[error("peer restarted")]
    PeerRestarted,
    #[error("transport halves belong to different links")]
    MismatchedHalves,
    #[error("io: {0}")]
    #[cfg(feature = "std")]
    Io(#[from] std::io::Error),

    #[error("uio: {0:?}")]
    #[cfg(all(feature = "std", target_os = "linux"))]
    Uio(UioError),

    #[error("descriptor: {0}")]
    Descriptor(#[from] DescriptorError),

    #[error("channel {0} out of range (device has {1})")]
    ChannelOutOfRange(u8, u8),

    #[error("doorbell error")]
    Doorbell(D::Error),

    #[error("no available channel")]
    NoChannel,

    #[error("acknowledgement is not wired for this channel")]
    AckNotEnabled,

    #[error("peer rejected the message: payload failed its integrity check")]
    PeerIntegrityError,

    #[error("payload too large: {payload_len} bytes exceeds channel capacity {capacity}")]
    PayloadTooLarge { payload_len: usize, capacity: usize },

    #[error("unknown error")]
    #[default]
    Unknown,
}

#[cfg(all(feature = "std", target_os = "linux"))]
impl<D: Doorbell> From<UioError> for Error<D> {
    fn from(e: UioError) -> Self {
        Self::Uio(e)
    }
}
