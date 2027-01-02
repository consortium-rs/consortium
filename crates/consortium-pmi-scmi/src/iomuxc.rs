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

//! i.MX IOMUXC routes over the System Manager's PINCTRL protocol.
//!
//! The i.MX 95/952 System Manager accepts none of the SCMI spec's standard
//! configuration types. A pin is set with four OEM types instead, which name its
//! IOMUXC registers' values directly:
//!
//! | Type          | Value                                        | Register        |
//! | ------------- | -------------------------------------------- | --------------- |
//! | [`MUX`]       | `MUX_MODE` with `SION` at bit 4               | the pad's mux   |
//! | [`CONFIG`]    | the whole pad-control word                    | the pad control |
//! | [`DAISY_ID`]  | (input-select offset − daisy base) / 4        | none: names one |
//! | [`DAISY_CFG`] | the input-select value, for that daisy id     | input select    |
//!
//! The pin id is the mux register's offset over four. The numbers are the
//! System Manager's own (`PINCTRL_TYPE_*` in `sm/rpc/scmi/rpc_scmi_pinctrl.c`,
//! `nxp-imx/imx-sm` at `e959778`, the `submodules/imx-sm` pin), and Linux sends
//! the same (`IMX_SCMI_PIN_*` in `drivers/pinctrl/freescale/pinctrl-imx-scmi.c`).
//! The System Manager checks the agent's pin rights for `MUX` and `CONFIG`, and
//! its daisy rights for `DAISY_CFG`; a missing right is `DENIED`.
//!
//! [`Route`] is the pure half: a [`Mux::Iomuxc`] route and its settings in, the
//! pairs out. `CONFIG` replaces the whole word, so settings that touch only some
//! bits need the current word first (`PINCTRL_SETTINGS_GET`, which the System
//! Manager answers for `CONFIG` without a rights check).

use consortium_hal::pinctrl::{IomuxcLayout, Mux, PadError, PinConfig};
use consortium_hal::pmi::PinId;

/// The pad's mux register value (`MUX_MODE`, `SION` at bit 4).
pub const MUX: u32 = 192;
/// The pad-control register value.
pub const CONFIG: u32 = 193;
/// The daisy (input-select) register the next [`DAISY_CFG`] in the same message
/// writes.
pub const DAISY_ID: u32 = 194;
/// The input-select register value.
pub const DAISY_CFG: u32 = 195;
/// The pad's extended mux value (i.MX 94's `EXT` field). Not sent for i.MX
/// 95/952 routes, which have none.
pub const EXT: u32 = 196;

/// The most pairs one route sends: `CONFIG`, `DAISY_ID`, `DAISY_CFG`, `MUX`.
pub const MAX_PAIRS: usize = 4;

/// One [`Mux::Iomuxc`] route, resolved against the chip's [`IomuxcLayout`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    /// The System Manager's pin id: the mux register offset over four.
    pub pin: PinId,
    /// The `MUX` value: the mode, with `SION` at bit 4.
    pub mux: u32,
    /// The daisy id and input-select value, when the route has one.
    pub daisy: Option<(u32, u32)>,
    /// The pad-control `(mask, value)` the settings write, or `None` when they
    /// touch no pad-control bit, so `CONFIG` is not sent at all.
    pub control: Option<(u32, u32)>,
}

impl Route {
    /// Resolve `route` and its settings.
    ///
    /// Refuses anything but [`Mux::Iomuxc`], and an input-select register below
    /// the layout's daisy base ([`PadError::UnsupportedMux`]); settings the
    /// layout cannot encode are the layout's error.
    pub fn new(layout: &IomuxcLayout, route: Mux, configs: &[PinConfig]) -> Result<Self, PadError> {
        let Mux::Iomuxc {
            mux,
            mode,
            input,
            config: _,
            sion,
        } = route
        else {
            return Err(PadError::UnsupportedMux);
        };
        let daisy = match input {
            Some((offset, value)) => {
                let index = offset
                    .checked_sub(layout.daisy_base)
                    .ok_or(PadError::UnsupportedMux)?;
                Some((u32::from(index) / 4, u32::from(value)))
            }
            None => None,
        };
        let (mask, value) = (layout.pad_control)(configs)?;
        Ok(Self {
            pin: PinId(u32::from(mux) / 4),
            mux: u32::from(mode) | (u32::from(sion) << 4),
            daisy,
            control: (mask != 0).then_some((mask, value)),
        })
    }

    /// The pairs to send, given the pad's current pad-control word (read only
    /// when [`control`](Self::control) is `Some`).
    ///
    /// The order is the register backend's: pad control, then input select,
    /// then the mux last, so the pad switches function already configured.
    /// `DAISY_ID` comes straight before its `DAISY_CFG`.
    pub fn pairs(&self, current_control: u32) -> ([(u32, u32); MAX_PAIRS], usize) {
        let mut pairs = [(0, 0); MAX_PAIRS];
        let mut len = 0;
        let mut push = |pair| {
            pairs[len] = pair;
            len += 1;
        };
        if let Some((mask, value)) = self.control {
            push((CONFIG, (current_control & !mask) | value));
        }
        if let Some((id, value)) = self.daisy {
            push((DAISY_ID, id));
            push((DAISY_CFG, value));
        }
        push((MUX, self.mux));
        (pairs, len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// i.MX 95's layout with the HAL's pad-control bits for pull-up only.
    fn layout() -> IomuxcLayout {
        IomuxcLayout {
            daisy_base: 0x408,
            pad_control: |configs| match configs {
                [] => Ok((0, 0)),
                [PinConfig::PullUp] => Ok((0x600, 0x200)),
                [other, ..] => Err(PadError::UnsupportedConfig(*other)),
            },
        }
    }

    #[test]
    fn a_daisy_route_sends_config_daisy_then_mux() {
        // LPUART3 RX on GPIO_IO15, as i.MX 95's generated map routes it: pin
        // 0x4c / 4 = 19, daisy (0x558 - 0x408) / 4 = 84.
        let route = Mux::Iomuxc {
            mux: 0x4c,
            mode: 1,
            input: Some((0x558, 1)),
            config: 0x250,
            sion: false,
        };
        let route = Route::new(&layout(), route, &[PinConfig::PullUp]).unwrap();
        assert_eq!(route.pin, PinId(19));
        let (pairs, len) = route.pairs(0xff00_0d1e);
        assert_eq!(
            pairs[..len],
            [
                (CONFIG, 0xff00_0b1e),
                (DAISY_ID, 84),
                (DAISY_CFG, 1),
                (MUX, 1)
            ]
        );
    }

    #[test]
    fn no_settings_leave_the_pad_control_alone() {
        let route = Mux::Iomuxc {
            mux: 0x3c,
            mode: 5,
            input: None,
            config: 0x240,
            sion: true,
        };
        let route = Route::new(&layout(), route, &[]).unwrap();
        assert_eq!(route.control, None);
        let (pairs, len) = route.pairs(0);
        assert_eq!(pairs[..len], [(MUX, 0x15)]);
    }

    #[test]
    fn foreign_routes_and_low_daisies_are_refused() {
        assert_eq!(
            Route::new(&layout(), Mux::Af(3), &[]),
            Err(PadError::UnsupportedMux)
        );
        let below = Mux::Iomuxc {
            mux: 0,
            mode: 0,
            input: Some((0x404, 0)),
            config: 0x204,
            sion: false,
        };
        assert_eq!(
            Route::new(&layout(), below, &[]),
            Err(PadError::UnsupportedMux)
        );
        let any = Mux::Iomuxc {
            mux: 0,
            mode: 0,
            input: None,
            config: 0x204,
            sion: false,
        };
        assert_eq!(
            Route::new(&layout(), any, &[PinConfig::OpenDrain]),
            Err(PadError::UnsupportedConfig(PinConfig::OpenDrain))
        );
    }
}
