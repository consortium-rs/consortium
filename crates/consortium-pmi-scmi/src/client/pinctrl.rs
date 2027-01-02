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

//! The PINCTRL protocol (0x19), as [`PinctrlProvider`].
//!
//! Both operations are `PINCTRL_SETTINGS_CONFIGURE` on a single pin (selector
//! type `PIN`): a function select sets attribute bit 10 and carries no
//! configurations; a configure sends `(type, value)` pairs with the function id
//! `0xFFFF_FFFF` ("unchanged"), split across as many messages as the channel
//! needs ([`settings_messages`]).
//!
//! The blocking forms ([`Client::blocking_pin_setting`],
//! [`Client::blocking_pin_configure`]) are what the claim seam's pad applier
//! uses; they take raw pairs, because the i.MX System Manager accepts only its
//! own types ([`crate::iomuxc`]).

use consortium_core::{Doorbell, MaybeSend, Region};
use consortium_hal::pmi::{FunctionId, PinConfig, PinId, PinctrlProvider};

use super::{Client, word, words};
use crate::{Error, ProtocolError, ProtocolId, iomuxc};

/// `PINCTRL_SETTINGS_GET`.
pub const SETTINGS_GET: u8 = 0x5;
/// `PINCTRL_SETTINGS_CONFIGURE`.
pub const SETTINGS_CONFIGURE: u8 = 0x6;

/// Selector type `PIN` (attributes bits 1:0).
const SELECTOR_PIN: u32 = 0;
/// Attributes bit 10: the function id is valid and should be applied.
const FUNCTION_VALID: u32 = 1 << 10;
/// Function id meaning "leave the function as it is".
const FUNCTION_UNCHANGED: u32 = 0xffff_ffff;
/// identifier, function id, attributes.
const FIXED_WORDS: usize = 3;
/// Attributes bits 9:2 carry the configuration count.
const MAX_CONFIGS_PER_MESSAGE: usize = 0xff;

/// The SCMI `(type, value)` pair for one setting, per the spec's configuration
/// type table (Linux `enum scmi_pinctrl_conf_type`). Flag-like settings send `1`.
fn encode(config: PinConfig) -> (u32, u32) {
    match config {
        PinConfig::BiasDisable => (2, 1),
        PinConfig::PullUp => (4, 1),
        PinConfig::PullDown => (6, 1),
        PinConfig::OpenDrain => (7, 1),
        PinConfig::PushPull => (9, 1),
        PinConfig::DriveStrength(v) => (10, v),
        PinConfig::InputSchmitt(on) => (15, u32::from(on)),
        PinConfig::SlewRate(v) => (20, v),
        PinConfig::Vendor { kind, value } => (u32::from(kind), value),
        // `PinConfig` is `#[non_exhaustive]`; a new variant needs an encoding here.
        #[allow(unreachable_patterns)]
        _ => unreachable!("unencoded PinConfig variant"),
    }
}

/// How many `(type, value)` pairs one `PINCTRL_SETTINGS_CONFIGURE` can carry in
/// `capacity` payload bytes: the three fixed words, then eight bytes a pair.
///
/// On the System Manager's 128-byte buffers (100 payload bytes, a 104-byte
/// message with its header) that is 11, which is also its own limit
/// (`PINCTRL_MAX_CONFIGS_T` in `sm/rpc/scmi/rpc_scmi_pinctrl.c`).
pub const fn configs_per_message(capacity: usize) -> usize {
    let room = (capacity / 4).saturating_sub(FIXED_WORDS) / 2;
    if room > MAX_CONFIGS_PER_MESSAGE {
        MAX_CONFIGS_PER_MESSAGE
    } else {
        room
    }
}

/// Split `pairs` into consecutive `PINCTRL_SETTINGS_CONFIGURE` messages of at
/// most `per_message` pairs each, in order.
///
/// A pair of type [`iomuxc::DAISY_ID`] stays in the same message as the pair
/// after it: the System Manager keeps the daisy id it names only until the end
/// of the message, for the [`iomuxc::DAISY_CFG`] that follows. A message of
/// one pair cannot keep them together, so `per_message` below two yields a
/// lone `DAISY_ID` as it is; [`Client::blocking_pin_configure`] refuses that
/// window before sending anything.
pub fn settings_messages(
    pairs: &[(u32, u32)],
    per_message: usize,
) -> impl Iterator<Item = &[(u32, u32)]> {
    let per_message = per_message.max(1);
    let mut rest = pairs;
    core::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut take = per_message.min(rest.len());
        if take < rest.len() && take > 1 && rest[take - 1].0 == iomuxc::DAISY_ID {
            take -= 1;
        }
        let (message, tail) = rest.split_at(take);
        rest = tail;
        Some(message)
    })
}

/// Encode one `PINCTRL_SETTINGS_CONFIGURE` that leaves the function alone.
/// Returns the buffer and the bytes used.
fn configure_request(
    pin: PinId,
    pairs: &[(u32, u32)],
) -> ([u8; (FIXED_WORDS + 2 * MAX_CONFIGS_PER_MESSAGE) * 4], usize) {
    let mut buf = [0u8; (FIXED_WORDS + 2 * MAX_CONFIGS_PER_MESSAGE) * 4];
    let attributes = SELECTOR_PIN | ((pairs.len() as u32) << 2);
    buf[..12].copy_from_slice(&words::<12>(&[pin.0, FUNCTION_UNCHANGED, attributes]));
    for (i, (kind, value)) in pairs.iter().enumerate() {
        let at = 12 + i * 8;
        buf[at..at + 4].copy_from_slice(&kind.to_le_bytes());
        buf[at + 4..at + 8].copy_from_slice(&value.to_le_bytes());
    }
    (buf, 12 + pairs.len() * 8)
}

impl<R: Region, D: Doorbell> Client<R, D> {
    /// One configuration value of `pin`: `PINCTRL_SETTINGS_GET` for the single
    /// type `kind` (config flag 0), blocking until the platform answers or
    /// `expired` reports the deadline passed ([`Error::TimedOut`]).
    pub fn blocking_pin_setting(
        &mut self,
        pin: PinId,
        kind: u32,
        expired: impl FnMut() -> bool,
    ) -> Result<u32, Error<D::Error>> {
        // Attributes: config flag 19:18 = 0 (one type), selector 17:16 = PIN,
        // skip 15:8 = 0, type 7:0.
        let req = words::<8>(&[pin.0, (SELECTOR_PIN << 16) | (kind & 0xff)]);
        // function_selected, num_configs, then the (type, value) pair.
        let mut resp = [0u8; 16];
        self.blocking_call_exact(ProtocolId::PINCTRL, SETTINGS_GET, &req, &mut resp, expired)?;
        if word(&resp, 1) & 0xff != 1 || word(&resp, 2) != kind {
            return Err(ProtocolError::UnexpectedSetting {
                requested: kind,
                received: word(&resp, 2),
            }
            .into());
        }
        Ok(word(&resp, 3))
    }

    /// Send `pairs` for `pin` with `PINCTRL_SETTINGS_CONFIGURE`, leaving its
    /// function unchanged, split to the window by [`settings_messages`]. One
    /// deadline spans every message.
    ///
    /// The pairs are applied in order, message by message; a refusal stops at
    /// the message that was refused, with the earlier ones already applied.
    pub fn blocking_pin_configure(
        &mut self,
        pin: PinId,
        pairs: &[(u32, u32)],
        mut expired: impl FnMut() -> bool,
    ) -> Result<(), Error<D::Error>> {
        let per_message = configs_per_message(self.payload_capacity());
        if per_message < 2 && pairs.iter().any(|&(kind, _)| kind == iomuxc::DAISY_ID) {
            return Err(ProtocolError::RequestTooLarge {
                len: (FIXED_WORDS + 4) * 4,
                capacity: self.payload_capacity(),
            }
            .into());
        }
        for message in settings_messages(pairs, per_message) {
            let (req, len) = configure_request(pin, message);
            self.blocking_call(
                ProtocolId::PINCTRL,
                SETTINGS_CONFIGURE,
                &req[..len],
                &mut [],
                &mut expired,
            )?;
        }
        Ok(())
    }
}

impl<R, D> PinctrlProvider for Client<R, D>
where
    R: Region + MaybeSend,
    D: Doorbell + MaybeSend,
{
    type Error = Error<D::Error>;

    async fn set_function(&mut self, pin: PinId, function: FunctionId) -> Result<(), Self::Error> {
        let req = words::<12>(&[pin.0, function.0, SELECTOR_PIN | FUNCTION_VALID]);
        self.call(ProtocolId::PINCTRL, SETTINGS_CONFIGURE, &req, &mut [])
            .await?;
        Ok(())
    }

    async fn set_config(&mut self, pin: PinId, configs: &[PinConfig]) -> Result<(), Self::Error> {
        let per_message = configs_per_message(self.payload_capacity()).max(1);
        let mut pairs = [(0u32, 0u32); MAX_CONFIGS_PER_MESSAGE];
        for chunk in configs.chunks(per_message) {
            for (pair, config) in pairs.iter_mut().zip(chunk) {
                *pair = encode(*config);
            }
            let (req, len) = configure_request(pin, &pairs[..chunk.len()]);
            self.call(
                ProtocolId::PINCTRL,
                SETTINGS_CONFIGURE,
                &req[..len],
                &mut [],
            )
            .await?;
        }
        Ok(())
    }
}
