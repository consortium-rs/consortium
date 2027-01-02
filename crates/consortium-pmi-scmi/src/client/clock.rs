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

//! The CLOCK protocol (0x14), as [`ClockProvider`].
//!
//! `CLOCK_CONFIG_SET` grew an OEM word in protocol version 3.0; the client asks
//! the platform's clock version once and sends the matching layout, as Linux's
//! `clock.c` does.

use consortium_core::{Doorbell, MaybeSend, Region};
use consortium_hal::pmi::{ClockId, ClockProvider};

use super::{Client, word, words};
use crate::{Error, ProtocolId};

/// `CLOCK_RATE_SET`.
pub const RATE_SET: u8 = 0x5;
/// `CLOCK_RATE_GET`.
pub const RATE_GET: u8 = 0x6;
/// `CLOCK_CONFIG_SET`.
pub const CONFIG_SET: u8 = 0x7;

/// `CLOCK_CONFIG_SET` attributes: state `ENABLE` (bits 1:0).
const STATE_ENABLE: u32 = 1;
/// `CLOCK_CONFIG_SET` attributes: state `DISABLE`.
const STATE_DISABLE: u32 = 0;

/// The `CLOCK_CONFIG_SET` parameters for clock protocol major version `major`:
/// the request bytes and how many of them to send.
fn config_set_request(major: u16, id: ClockId, state: u32) -> ([u8; 12], usize) {
    if major >= 3 {
        // id, attributes, oem_config_val (no OEM type)
        (words::<12>(&[id.0, state, 0]), 12)
    } else {
        let mut req = [0u8; 12];
        req[..8].copy_from_slice(&words::<8>(&[id.0, state]));
        (req, 8)
    }
}

impl<R: Region, D: Doorbell> Client<R, D> {
    async fn clock_config_set(&mut self, id: ClockId, state: u32) -> Result<(), Error<D::Error>> {
        let major = match self.clock_major {
            Some(major) => major,
            None => {
                let major = self.protocol_version(ProtocolId::CLOCK).await?.major();
                self.clock_major = Some(major);
                major
            }
        };
        let (req, len) = config_set_request(major, id, state);
        self.call(ProtocolId::CLOCK, CONFIG_SET, &req[..len], &mut [])
            .await?;
        Ok(())
    }

    fn blocking_clock_config_set(
        &mut self,
        id: ClockId,
        state: u32,
        mut expired: impl FnMut() -> bool,
    ) -> Result<(), Error<D::Error>> {
        let major = match self.clock_major {
            Some(major) => major,
            None => {
                let major = self
                    .blocking_protocol_version(ProtocolId::CLOCK, &mut expired)?
                    .major();
                self.clock_major = Some(major);
                major
            }
        };
        let (req, len) = config_set_request(major, id, state);
        self.blocking_call(ProtocolId::CLOCK, CONFIG_SET, &req[..len], &mut [], expired)?;
        Ok(())
    }

    /// [`ClockProvider::enable`] without an executor, for a synchronous claim:
    /// spin until the platform answers or `expired` reports the deadline passed
    /// ([`Error::TimedOut`]). `expired` spans the whole operation, including the
    /// one-time clock protocol version query.
    pub fn blocking_clock_enable(
        &mut self,
        id: ClockId,
        expired: impl FnMut() -> bool,
    ) -> Result<(), Error<D::Error>> {
        self.blocking_clock_config_set(id, STATE_ENABLE, expired)
    }

    /// [`ClockProvider::disable`] without an executor; see
    /// [`blocking_clock_enable`](Self::blocking_clock_enable).
    pub fn blocking_clock_disable(
        &mut self,
        id: ClockId,
        expired: impl FnMut() -> bool,
    ) -> Result<(), Error<D::Error>> {
        self.blocking_clock_config_set(id, STATE_DISABLE, expired)
    }

    /// [`ClockProvider::rate`] without an executor, for the rate snapshot
    /// generated `init()` takes; see
    /// [`blocking_clock_enable`](Self::blocking_clock_enable).
    ///
    /// The System Manager answers `CLOCK_RATE_GET` for every clock, whatever
    /// the agent's rights on it (`rpc_scmi_clock.c` checks only the id), so a
    /// shared root this core may not gate can still be read.
    pub fn blocking_clock_rate(
        &mut self,
        id: ClockId,
        expired: impl FnMut() -> bool,
    ) -> Result<u64, Error<D::Error>> {
        let mut out = [0u8; 8];
        self.blocking_call_exact(
            ProtocolId::CLOCK,
            RATE_GET,
            &words::<4>(&[id.0]),
            &mut out,
            expired,
        )?;
        Ok(u64::from(word(&out, 0)) | (u64::from(word(&out, 1)) << 32))
    }
}

impl<R, D> ClockProvider for Client<R, D>
where
    R: Region + MaybeSend,
    D: Doorbell + MaybeSend,
{
    type Error = Error<D::Error>;

    fn enable(&mut self, id: ClockId) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend {
        self.clock_config_set(id, STATE_ENABLE)
    }

    fn disable(
        &mut self,
        id: ClockId,
    ) -> impl Future<Output = Result<(), Self::Error>> + MaybeSend {
        self.clock_config_set(id, STATE_DISABLE)
    }

    async fn set_rate(&mut self, id: ClockId, hz: u64) -> Result<(), Self::Error> {
        // flags (synchronous, exact), id, rate low, rate high
        let req = words::<16>(&[0, id.0, hz as u32, (hz >> 32) as u32]);
        self.call(ProtocolId::CLOCK, RATE_SET, &req, &mut [])
            .await?;
        Ok(())
    }

    async fn rate(&mut self, id: ClockId) -> Result<u64, Self::Error> {
        let mut out = [0u8; 8];
        self.call_exact(ProtocolId::CLOCK, RATE_GET, &words::<4>(&[id.0]), &mut out)
            .await?;
        Ok(u64::from(word(&out, 0)) | (u64::from(word(&out, 1)) << 32))
    }
}
