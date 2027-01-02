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

use embedded_can::{Id, StandardId};

/// Exact receive identifiers to program into a CAN controller.
///
/// An empty list accepts all standard and extended identifiers. Entries match
/// both data and classic remote frames of the specified identifier format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filters {
    ids: [Id; Self::MAX_IDS],
    count: u8,
}

impl Filters {
    /// Maximum number of exact identifiers in one filter table.
    pub const MAX_IDS: usize = 8;

    /// Accept every identifier.
    pub const ALL: Self = Self {
        ids: [Id::Standard(StandardId::ZERO); Self::MAX_IDS],
        count: 0,
    };

    /// Accept one identifier.
    pub const fn exact(id: Id) -> Self {
        let mut filters = Self::ALL;
        filters.ids[0] = id;
        filters.count = 1;
        filters
    }

    /// Accept the provided identifiers, or return `None` if the table is full.
    pub fn from_ids(ids: &[Id]) -> Option<Self> {
        if ids.len() > Self::MAX_IDS {
            return None;
        }
        let mut filters = Self::ALL;
        filters.ids[..ids.len()].copy_from_slice(ids);
        filters.count = ids.len() as u8;
        Some(filters)
    }

    /// The accepted identifiers. An empty slice means accept all.
    pub fn ids(&self) -> &[Id] {
        &self.ids[..usize::from(self.count)]
    }
}

impl Default for Filters {
    fn default() -> Self {
        Self::ALL
    }
}

#[cfg(feature = "defmt")]
impl defmt::Format for Filters {
    fn format(&self, f: defmt::Formatter<'_>) {
        defmt::write!(f, "Filters {{ count: {} }}", self.count);
    }
}

/// CAN FD data-phase configuration for use with `new_fd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub struct FdConfig {
    /// Data-phase bit rate when the frame requests bit-rate switching, in Hz.
    pub data_bitrate: u32,
}

impl Default for FdConfig {
    fn default() -> Self {
        Self {
            data_bitrate: 2_000_000,
        }
    }
}

/// A CAN frame. The default capacity of eight bytes selects classic CAN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame<const N: usize = 8> {
    id: Id,
    remote: bool,
    fd: bool,
    brs: bool,
    dlc: u8,
    data: [u8; N],
}

/// A CAN FD frame with up to 64 bytes, or a classic frame received in FD mode.
pub type FdFrame = Frame<64>;

const FD_LENGTHS: [usize; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 20, 24, 32, 48, 64];

/// Decode a four-bit data length code to a byte count.
#[doc(hidden)]
pub const fn dlc_to_len(dlc: u8, fd: bool) -> usize {
    let dlc = (dlc & 0xF) as usize;
    if fd {
        FD_LENGTHS[dlc]
    } else if dlc > 8 {
        8
    } else {
        dlc
    }
}

impl<const N: usize> Frame<N> {
    /// Construct a frame from a hardware header and payload.
    #[doc(hidden)]
    pub fn from_wire(id: Id, remote: bool, fd: bool, brs: bool, dlc: u8, data: [u8; N]) -> Self {
        let fd = fd && N == 64;
        Self {
            id,
            remote: remote && !fd,
            fd,
            brs: brs && fd,
            dlc: dlc & 0xF,
            data,
        }
    }

    /// Whether the frame uses the CAN FD format.
    pub fn is_fd(&self) -> bool {
        self.fd
    }

    /// Whether the frame switches to the configured data-phase bit rate.
    pub fn bit_rate_switch(&self) -> bool {
        self.brs
    }

    /// Encoded four-bit DLC for the controller header.
    #[doc(hidden)]
    pub fn wire_dlc(&self) -> u8 {
        self.dlc
    }

    fn build(id: Id, payload: &[u8], fd: bool, brs: bool) -> Option<Self> {
        if payload.len() > N {
            return None;
        }
        let dlc = if fd {
            FD_LENGTHS.iter().position(|&len| len == payload.len())?
        } else {
            payload.len()
        };
        let mut data = [0; N];
        data[..payload.len()].copy_from_slice(payload);
        Some(Self::from_wire(id, false, fd, brs, dlc as u8, data))
    }
}

impl FdFrame {
    /// Create an FD frame with explicit bit-rate switching. Payloads above
    /// eight bytes must be 12, 16, 20, 24, 32, 48, or 64 bytes long.
    pub fn new_with_brs(id: impl Into<Id>, data: &[u8], brs: bool) -> Option<Self> {
        Self::build(id.into(), data, true, brs)
    }
}

impl From<Frame> for FdFrame {
    fn from(frame: Frame) -> Self {
        let mut data = [0; 64];
        data[..8].copy_from_slice(&frame.data);
        Self::from_wire(frame.id, frame.remote, false, false, frame.dlc, data)
    }
}

impl<const N: usize> embedded_can::Frame for Frame<N> {
    fn new(id: impl Into<Id>, data: &[u8]) -> Option<Self> {
        let fd = N == 64;
        if !fd && data.len() > 8 {
            return None;
        }
        Self::build(id.into(), data, fd, fd)
    }

    fn new_remote(id: impl Into<Id>, dlc: usize) -> Option<Self> {
        // Remote requests always use the classic frame format, including on
        // an FD-capable bus.
        (dlc <= 8 && dlc <= N)
            .then(|| Self::from_wire(id.into(), true, false, false, dlc as u8, [0; N]))
    }

    fn is_extended(&self) -> bool {
        matches!(self.id, Id::Extended(_))
    }

    fn is_remote_frame(&self) -> bool {
        self.remote
    }

    fn id(&self) -> Id {
        self.id
    }

    fn dlc(&self) -> usize {
        dlc_to_len(self.dlc, self.fd).min(N)
    }

    fn data(&self) -> &[u8] {
        &self.data[..self.dlc()]
    }
}

#[cfg(feature = "defmt")]
impl<const N: usize> defmt::Format for Frame<N> {
    fn format(&self, f: defmt::Formatter<'_>) {
        use embedded_can::Frame as _;
        let (extended, id) = match self.id {
            Id::Standard(id) => (false, u32::from(id.as_raw())),
            Id::Extended(id) => (true, id.as_raw()),
        };
        defmt::write!(
            f,
            "Frame {{ id: {=u32:#010x}, extended: {}, remote: {}, fd: {}, brs: {}, data: {=[u8]:02x} }}",
            id,
            extended,
            self.remote,
            self.fd,
            self.brs,
            self.data()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_can::Frame as _;

    #[test]
    fn fd_uses_wire_dlc_quantization_and_preserves_classic_frames() {
        let id = StandardId::ZERO;
        for (code, len) in FD_LENGTHS.into_iter().enumerate() {
            let data = [0xA5; 64];
            let fd = FdFrame::new(id, &data[..len]).unwrap();
            assert_eq!(fd.wire_dlc(), code as u8);
            assert_eq!(fd.dlc(), len);
            assert_eq!(fd.data(), &data[..len]);
            assert!(fd.is_fd() && fd.bit_rate_switch());
        }
        assert!(FdFrame::new(id, &[0; 10]).is_none());
        let classic = FdFrame::from(Frame::<8>::new_remote(id, 8).unwrap());
        assert!(classic.is_remote_frame());
        assert!(!classic.is_fd() && !classic.bit_rate_switch());
        assert_eq!(classic.dlc(), 8);
        let fd = FdFrame::new_with_brs(id, &[0; 64], false).unwrap();
        assert!(fd.is_fd() && !fd.bit_rate_switch());
    }
}
