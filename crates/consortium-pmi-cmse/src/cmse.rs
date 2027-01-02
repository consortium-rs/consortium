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

//! The non-secure side: the claim backend and clock provider that call the
//! secure stage's entry points.

use consortium_hal::{
    claim::{ClaimBackend, ClaimError, ClockKey},
    pinctrl::{Mux, PadApplier, PadError, PadId, PinConfig},
    pmi::{ClockId, ClockProvider},
};

use crate::__stage::status;

/// A handle on the secure stage's CMSE services.
///
/// Generated `init()` installs one in `hal-imx9`'s claim slot, so driver
/// constructors claim their clocks through it, and `assign_pins!` claims pads.
/// Each request is checked against the grant table on the secure side.
#[derive(Clone, Copy, Debug)]
pub struct Cmse {
    read_rate: fn(u32) -> Option<u64>,
}

/// What `__pmi_cmse_version()` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Version {
    /// The service ABI version.
    pub abi: u8,
    /// The low 24 bits of the grant table's hash.
    pub table: u32,
}

/// A refusal from the services, for [`ClockProvider`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error {
    /// The grant table has no entry for the request.
    NotGranted,
    /// An argument was malformed.
    InvalidArgument,
    /// A reference count would overflow, or the gate was not enabled.
    Count,
    /// The services do not provide the operation. Rates are never changed.
    Unsupported,
    /// A status this version does not know.
    Unknown(u32),
}

impl Error {
    fn from_status(status: u32) -> Result<(), Self> {
        match status {
            status::OK => Ok(()),
            status::NOT_GRANTED => Err(Self::NotGranted),
            status::INVALID => Err(Self::InvalidArgument),
            status::COUNT => Err(Self::Count),
            status::UNSUPPORTED => Err(Self::Unsupported),
            other => Err(Self::Unknown(other)),
        }
    }
}

impl Cmse {
    /// Create the handle.
    ///
    /// # Safety
    ///
    /// The firmware links `stage!`, and the caller runs non-secure after its
    /// handover. From secure state, an entry point's `bxns lr` would branch to
    /// the caller in non-secure state.
    pub const unsafe fn new() -> Self {
        Self {
            read_rate: |_| None,
        }
    }

    /// Use a platform reader for live rates, keyed by LPCG offset.
    ///
    /// The callback must only read registers already granted to non-secure code.
    pub const fn with_rate_reader(mut self, read_rate: fn(u32) -> Option<u64>) -> Self {
        self.read_rate = read_rate;
        self
    }

    /// The service ABI version and table hash the secure side was built with.
    pub fn version(&self) -> Version {
        let word = calls::version();
        Version {
            abi: (word >> 24) as u8,
            table: word & 0x00ff_ffff,
        }
    }

    fn enable(&mut self, key: u32) -> Result<(), Error> {
        Error::from_status(calls::clock_enable(key))
    }

    fn disable(&mut self, key: u32) -> Result<(), Error> {
        Error::from_status(calls::clock_disable(key))
    }
}

fn claim_error(error: Error) -> ClaimError {
    match error {
        Error::NotGranted => ClaimError::NotGranted,
        Error::InvalidArgument => ClaimError::Denied(status::INVALID as i32),
        Error::Count => ClaimError::Denied(status::COUNT as i32),
        Error::Unsupported => ClaimError::Denied(status::UNSUPPORTED as i32),
        Error::Unknown(status) => ClaimError::Denied(status as i32),
    }
}

impl ClaimBackend for Cmse {
    fn clock_enable(&mut self, key: ClockKey) -> Result<(), ClaimError> {
        self.enable(key.0).map_err(claim_error)
    }

    fn clock_disable(&mut self, key: ClockKey) -> Result<(), ClaimError> {
        self.disable(key.0).map_err(claim_error)
    }
}

impl PadApplier for Cmse {
    unsafe fn apply(
        &mut self,
        _pad: PadId,
        mux: Mux,
        configs: &[PinConfig],
    ) -> Result<(), PadError> {
        let [pad, mux, daisy, ctl] = encode_pad(mux, configs)?;
        match calls::pad_claim(pad, mux, daisy, ctl) {
            status::OK => Ok(()),
            status => Err(PadError::Denied(status as i32)),
        }
    }
}

/// The ids are LPCG offsets, the same keys the HAL's claims pass. The services
/// count references per gate and per block, shared with the HAL's claims, so
/// balance every `enable` with a `disable`. The futures resolve on their first
/// poll: the services never wait.
impl ClockProvider for Cmse {
    type Error = Error;

    async fn enable(&mut self, id: ClockId) -> Result<(), Self::Error> {
        Cmse::enable(self, id.0)
    }

    async fn disable(&mut self, id: ClockId) -> Result<(), Self::Error> {
        Cmse::disable(self, id.0)
    }

    /// Always [`Error::Unsupported`]: clock rates belong to Linux.
    async fn set_rate(&mut self, _id: ClockId, _hz: u64) -> Result<(), Self::Error> {
        Err(Error::Unsupported)
    }

    /// Read the live rate through the platform's CCM reader.
    async fn rate(&mut self, id: ClockId) -> Result<u64, Self::Error> {
        (self.read_rate)(id.0).ok_or(Error::Unsupported)
    }
}

/// The four words `__pmi_cmse_pad_claim` takes for an IOMUXC route: the mux
/// register offset, the mux word (mode, SION in bit 4), the daisy word (input
/// select offset in the high half, selector in the low half, zero for none) and
/// the pad control as `mask << 16 | value`. The generator writes the table
/// entry for the same manifest pad with the same encoding.
pub fn encode_pad(mux: Mux, configs: &[PinConfig]) -> Result<[u32; 4], PadError> {
    let Mux::Iomuxc {
        mux,
        mode,
        input,
        config: _,
        sion,
    } = mux
    else {
        return Err(PadError::UnsupportedMux);
    };
    let daisy = input.map_or(0, |(offset, select)| {
        u32::from(offset) << 16 | u32::from(select)
    });
    let (mask, value) = pad_bits(configs)?;
    Ok([
        u32::from(mux),
        u32::from(mode) | u32::from(sion) << 4,
        daisy,
        mask << 16 | value,
    ])
}

// Matches `hal-imx9`'s register applier: later settings of a field win.
fn pad_bits(configs: &[PinConfig]) -> Result<(u32, u32), PadError> {
    let mut mask = 0;
    let mut value = 0;
    for &setting in configs {
        let (field, bits) = match setting {
            PinConfig::BiasDisable => (0x600, 0),
            PinConfig::PullUp => (0x600, 0x200),
            PinConfig::PullDown => (0x600, 0x400),
            PinConfig::PushPull => (0x800, 0),
            PinConfig::OpenDrain => (0x800, 0x800),
            PinConfig::DriveStrength(strength @ 1..=6) => (0x7e, ((1 << strength) - 1) << 1),
            PinConfig::SlewRate(rate @ 0..=3) => (0x180, rate << 7),
            PinConfig::InputSchmitt(enabled) => (0x1000, u32::from(enabled) << 12),
            _ => return Err(PadError::UnsupportedConfig(setting)),
        };
        mask |= field;
        value = (value & !field) | bits;
    }
    Ok((mask, value))
}

#[cfg(all(target_arch = "arm", target_os = "none"))]
mod calls {
    unsafe extern "C" {
        fn __pmi_cmse_version() -> u32;
        fn __pmi_cmse_clock_enable(key: u32) -> u32;
        fn __pmi_cmse_clock_disable(key: u32) -> u32;
        fn __pmi_cmse_pad_claim(pad: u32, mux: u32, daisy: u32, ctl: u32) -> u32;
    }

    // SAFETY (all four): `Cmse::new` requires the linked stage and a non-secure
    // caller. Arguments are scalars, and the services check them against the table.
    pub(super) fn version() -> u32 {
        // SAFETY: See above.
        unsafe { __pmi_cmse_version() }
    }

    pub(super) fn clock_enable(key: u32) -> u32 {
        // SAFETY: See above.
        unsafe { __pmi_cmse_clock_enable(key) }
    }

    pub(super) fn clock_disable(key: u32) -> u32 {
        // SAFETY: See above.
        unsafe { __pmi_cmse_clock_disable(key) }
    }

    pub(super) fn pad_claim(pad: u32, mux: u32, daisy: u32, ctl: u32) -> u32 {
        // SAFETY: See above.
        unsafe { __pmi_cmse_pad_claim(pad, mux, daisy, ctl) }
    }
}

// Host builds have no secure side: every request is unsupported.
#[cfg(not(all(target_arch = "arm", target_os = "none")))]
mod calls {
    use crate::__stage::status::UNSUPPORTED;

    pub(super) fn version() -> u32 {
        crate::__stage::ABI_VERSION << 24
    }

    pub(super) fn clock_enable(_key: u32) -> u32 {
        UNSUPPORTED
    }

    pub(super) fn clock_disable(_key: u32) -> u32 {
        UNSUPPORTED
    }

    pub(super) fn pad_claim(_pad: u32, _mux: u32, _daisy: u32, _ctl: u32) -> u32 {
        UNSUPPORTED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTE: Mux = Mux::Iomuxc {
        mux: 0x98,
        mode: 2,
        input: Some((0x3cc, 1)),
        config: 0x248,
        sion: true,
    };

    #[test]
    fn encodes_route_and_pad_control_like_the_register_applier() {
        let words = encode_pad(
            ROUTE,
            &[
                PinConfig::PullUp,
                PinConfig::DriveStrength(4),
                PinConfig::SlewRate(2),
                PinConfig::OpenDrain,
            ],
        )
        .unwrap();
        // The same settings hal-imx9's test writes as 0x0b1e under mask 0x0ffe.
        assert_eq!(words, [0x98, 0x12, 0x03cc_0001, 0x0ffe_0b1e]);
        assert_eq!(encode_pad(ROUTE, &[]).unwrap()[3], 0);
    }

    #[test]
    fn a_later_setting_of_a_field_wins() {
        let words = encode_pad(
            ROUTE,
            &[PinConfig::DriveStrength(2), PinConfig::DriveStrength(5)],
        )
        .unwrap();
        assert_eq!(words[3], 0x7e << 16 | 0x3e);
    }

    #[test]
    fn rejects_non_iomuxc_routes_and_settings() {
        assert_eq!(encode_pad(Mux::Af(1), &[]), Err(PadError::UnsupportedMux));
        assert_eq!(
            encode_pad(ROUTE, &[PinConfig::DriveStrength(7)]),
            Err(PadError::UnsupportedConfig(PinConfig::DriveStrength(7)))
        );
    }

    #[test]
    fn statuses_map_onto_the_seam() {
        assert_eq!(Error::from_status(0), Ok(()));
        assert_eq!(
            Error::from_status(1).map_err(claim_error),
            Err(ClaimError::NotGranted)
        );
        assert_eq!(
            Error::from_status(3).map_err(claim_error),
            Err(ClaimError::Denied(3))
        );
        assert_eq!(Error::from_status(9), Err(Error::Unknown(9)));
    }

    #[test]
    fn set_rate_is_unsupported() {
        // SAFETY: The host stub has no secure side to call.
        let mut cmse = unsafe { Cmse::new() };
        assert_eq!(u32::from(cmse.version().abi), crate::__stage::ABI_VERSION);
        let future = ClockProvider::set_rate(&mut cmse, ClockId(0x8a00), 24_000_000);
        let waker = core::task::Waker::noop();
        let mut context = core::task::Context::from_waker(waker);
        let mut future = core::pin::pin!(future);
        assert_eq!(
            future.as_mut().poll(&mut context),
            core::task::Poll::Ready(Err(Error::Unsupported))
        );
    }
}
