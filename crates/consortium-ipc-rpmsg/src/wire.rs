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

//! Little-endian RPMsg messages. Buffers may be unaligned.

pub const BUFFER_SIZE: usize = 512;
pub const HEADER_SIZE: usize = 16;
pub const MTU: usize = BUFFER_SIZE - HEADER_SIZE;
pub const NS_ADDR: u32 = 53;
pub const NS_SIZE: usize = 40;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    ShortBuffer,
    PayloadTooLong,
    InvalidNameService,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub src: u32,
    pub dst: u32,
    pub len: u16,
    pub flags: u16,
}

impl Header {
    /// Write the header only. The reserved word is always zero on send.
    pub fn encode(self, buf: &mut [u8]) -> Result<(), Error> {
        if usize::from(self.len) > MTU {
            return Err(Error::PayloadTooLong);
        }
        let h = buf
            .first_chunk_mut::<HEADER_SIZE>()
            .ok_or(Error::ShortBuffer)?;
        h[0..4].copy_from_slice(&self.src.to_le_bytes());
        h[4..8].copy_from_slice(&self.dst.to_le_bytes());
        h[8..12].fill(0);
        h[12..14].copy_from_slice(&self.len.to_le_bytes());
        h[14..16].copy_from_slice(&self.flags.to_le_bytes());
        Ok(())
    }

    /// Decode a complete frame, excluding any trailing buffer padding.
    pub fn decode(buf: &[u8]) -> Result<(Self, &[u8]), Error> {
        let header = Self::from_bytes(buf.first_chunk().ok_or(Error::ShortBuffer)?)?;
        let payload = buf[HEADER_SIZE..]
            .get(..usize::from(header.len))
            .ok_or(Error::ShortBuffer)?;
        Ok((header, payload))
    }

    // The device reads just the header when it queues a descriptor.
    pub(crate) fn from_bytes(h: &[u8; HEADER_SIZE]) -> Result<Self, Error> {
        let len = u16::from_le_bytes([h[12], h[13]]);
        if usize::from(len) > MTU {
            return Err(Error::PayloadTooLong);
        }
        Ok(Self {
            src: u32::from_le_bytes(h[0..4].try_into().unwrap()),
            dst: u32::from_le_bytes(h[4..8].try_into().unwrap()),
            len,
            flags: u16::from_le_bytes([h[14], h[15]]),
        })
    }
}

/// Name-service CREATE or DESTROY. Names are byte strings without the terminator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameService<'a> {
    pub name: &'a [u8],
    pub addr: u32,
    pub destroy: bool,
}

impl<'a> NameService<'a> {
    pub fn encode(self) -> Result<[u8; NS_SIZE], Error> {
        if self.name.is_empty() || self.name.len() >= 32 || self.name.contains(&0) {
            return Err(Error::InvalidNameService);
        }
        let mut bytes = [0; NS_SIZE];
        bytes[..self.name.len()].copy_from_slice(self.name);
        bytes[32..36].copy_from_slice(&self.addr.to_le_bytes());
        bytes[36..40].copy_from_slice(&u32::from(self.destroy).to_le_bytes());
        Ok(bytes)
    }

    pub fn decode(buf: &'a [u8]) -> Result<Self, Error> {
        let bytes: &[u8; NS_SIZE] = buf.try_into().map_err(|_| Error::InvalidNameService)?;
        let end = bytes[..32]
            .iter()
            .position(|&b| b == 0)
            .filter(|&n| n != 0)
            .ok_or(Error::InvalidNameService)?;
        let destroy = match u32::from_le_bytes(bytes[36..40].try_into().unwrap()) {
            0 => false,
            1 => true,
            _ => return Err(Error::InvalidNameService),
        };
        Ok(Self {
            name: &bytes[..end],
            addr: u32::from_le_bytes(bytes[32..36].try_into().unwrap()),
            destroy,
        })
    }
}
