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

//! One SCMI channel, two users.
//!
//! A controller core has one agent channel to the platform, and two kinds of code
//! that need it: the HAL's claim seam, which driver constructors call
//! synchronously to open clock gates and route pads, and user code, which calls
//! the async `consortium_hal::pmi` providers at run time (to change a rate it
//! needs, for example). [`SharedClient`] holds the one [`Client`], and hands out
//! a handle for each:
//!
//! - [`ScmiClaims`] is the [`ClaimBackend`] generated `init()` installs with the
//!   chip HAL's `claim::install`. Its calls are blocking, with
//!   [`Completion::Poll`] and a [`Timeout`], because constructors are synchronous
//!   and may run before any executor.
//! - [`ScmiPlatform`] implements [`ClockProvider`], [`PinctrlProvider`],
//!   [`PowerProvider`] and [`ResetProvider`], completing with the client's own
//!   [`Completion`] (the doorbell, once `init()` has built the agent).
//!
//! Each request [leases](SharedClient::lease) the client out of a
//! critical-section mutex for the length of one exchange and puts it back when
//! done, including when an async call is cancelled. A request made while the
//! other user holds the lease is refused, not queued: [`ClaimError::Busy`]
//! through the seam, [`Error::ChannelBusy`] from a provider. The exchange in
//! progress is never touched, so the two users cannot interleave on the window.
//!
//! [`ClockProvider`]: consortium_hal::pmi::ClockProvider
//! [`PinctrlProvider`]: consortium_hal::pmi::PinctrlProvider
//! [`PowerProvider`]: consortium_hal::pmi::PowerProvider
//! [`ResetProvider`]: consortium_hal::pmi::ResetProvider

use core::{
    cell::RefCell,
    ops::{Deref, DerefMut},
};

use consortium_core::{Doorbell, MaybeSend, Region};
use consortium_hal::{
    claim::{ClaimBackend, ClaimError, ClockKey},
    pinctrl::{IomuxcLayout, Mux, PadApplier, PadError, PadId, PinConfig},
    pmi::{
        ClockId, ClockProvider, FunctionId, PinId, PinctrlProvider, PowerDomainId, PowerProvider,
        PowerState, ResetId, ResetProvider,
    },
    timeout::Timeout,
};
use critical_section::Mutex;

use crate::{Client, Completion, Error, iomuxc};

/// An SCMI [`Client`] shared between the claim seam and user code.
///
/// Usually placed in a `static` (a `StaticCell` in generated `init()`), so both
/// handles borrow it for `'static`.
pub struct SharedClient<R, D> {
    client: Mutex<RefCell<Option<Client<R, D>>>>,
}

impl<R, D> SharedClient<R, D> {
    /// Share `client`.
    pub const fn new(client: Client<R, D>) -> Self {
        Self {
            client: Mutex::new(RefCell::new(Some(client))),
        }
    }

    /// Take the client for one exchange, or `None` while another user holds it.
    ///
    /// The [`Lease`] puts the client back when dropped. Hold it only for the
    /// exchange: every other request fails while it is out.
    pub fn lease(&self) -> Option<Lease<'_, R, D>> {
        let client = critical_section::with(|cs| self.client.borrow_ref_mut(cs).take())?;
        Some(Lease {
            home: self,
            client: Some(client),
        })
    }

    /// The claim backend over this client, whose blocking calls each wait at
    /// most `timeout` for the platform.
    ///
    /// It routes no pads until given the chip's IOMUXC layout with
    /// [`ScmiClaims::with_iomuxc`].
    pub const fn claims(&self, timeout: Timeout) -> ScmiClaims<'_, R, D> {
        ScmiClaims {
            shared: self,
            timeout,
            iomuxc: None,
        }
    }

    /// The async provider handle over this client.
    pub const fn platform(&self) -> ScmiPlatform<'_, R, D> {
        ScmiPlatform { shared: self }
    }
}

/// The [`Client`] taken out of a [`SharedClient`] for one exchange; returned on
/// drop.
pub struct Lease<'a, R, D> {
    home: &'a SharedClient<R, D>,
    client: Option<Client<R, D>>,
}

impl<R, D> Deref for Lease<'_, R, D> {
    type Target = Client<R, D>;

    fn deref(&self) -> &Client<R, D> {
        self.client
            .as_ref()
            .expect("a lease holds its client until dropped")
    }
}

impl<R, D> DerefMut for Lease<'_, R, D> {
    fn deref_mut(&mut self) -> &mut Client<R, D> {
        self.client
            .as_mut()
            .expect("a lease holds its client until dropped")
    }
}

impl<R, D> Drop for Lease<'_, R, D> {
    fn drop(&mut self) {
        let client = self.client.take();
        critical_section::with(|cs| *self.home.client.borrow_ref_mut(cs) = client);
    }
}

/// The claim seam's view of a [`SharedClient`]: blocking, polled, and bounded by
/// a [`Timeout`].
///
/// Generated `init()` installs it with the chip HAL's `claim::install` before
/// any driver is built, and it stays installed. Clock keys are System Manager
/// clock ids: [`clock_enable`](ClaimBackend::clock_enable) sends
/// `CLOCK_CONFIG_SET` with state `ENABLE`, and never a rate or parent.
///
/// Given the chip's [`IomuxcLayout`], it is also the pad applier `assign_pins!`
/// goes through: each [`Mux::Iomuxc`] route becomes NXP's OEM
/// `PINCTRL_SETTINGS_CONFIGURE` pairs ([`iomuxc`]), split to the window.
pub struct ScmiClaims<'a, R, D> {
    shared: &'a SharedClient<R, D>,
    timeout: Timeout,
    iomuxc: Option<IomuxcLayout>,
}

impl<'a, R, D> ScmiClaims<'a, R, D> {
    /// Route pads for a chip with this IOMUXC (the chip HAL's
    /// `pinctrl::IOMUXC`). Without it, [`apply`](PadApplier::apply) answers
    /// [`PadError::NoApplier`].
    pub const fn with_iomuxc(self, layout: IomuxcLayout) -> Self {
        Self {
            iomuxc: Some(layout),
            ..self
        }
    }
}

impl<R: Region, D: Doorbell> ScmiClaims<'_, R, D> {
    /// Run `exchange` on the leased client, polled, against a fresh deadline.
    /// `None` while the other user holds the client.
    fn with_client<T>(
        &self,
        exchange: impl FnOnce(&mut Client<R, D>, &mut dyn FnMut() -> bool) -> Result<T, Error<D::Error>>,
    ) -> Option<Result<T, Error<D::Error>>> {
        let mut client = self.shared.lease()?;
        // A blocking call polls the free bit; asking the platform to ring a line
        // nobody waits on would only leave the edge latched for a later waiter.
        let completion = client.completion();
        client.set_completion(Completion::Poll);
        let mut deadline = self.timeout.start();
        let result = exchange(&mut client, &mut || deadline.tick().is_err());
        client.set_completion(completion);
        Some(result)
    }

    fn claim(
        &self,
        exchange: impl FnOnce(
            &mut Client<R, D>,
            &mut dyn FnMut() -> bool,
        ) -> Result<(), Error<D::Error>>,
    ) -> Result<(), ClaimError> {
        self.with_client(exchange)
            .ok_or(ClaimError::Busy)?
            .map_err(claim_error)
    }
}

impl<R: Region, D: Doorbell> ScmiClaims<'_, R, D> {
    /// Read clock `id`'s rate in hertz with a blocking, polled
    /// `CLOCK_RATE_GET`, for the snapshot generated `init()` installs in the
    /// chip HAL (SUP-C3.3).
    ///
    /// This is not part of the claim seam: it gates nothing, and the System
    /// Manager answers it for any clock, including a shared root this core
    /// has no right to gate. Errors read as they do through the seam.
    pub fn clock_rate(&self, id: ClockId) -> Result<u64, ClaimError> {
        self.with_client(|client, expired| client.blocking_clock_rate(id, expired))
            .ok_or(ClaimError::Busy)?
            .map_err(claim_error)
    }
}

/// How a failed exchange reads through the claim seam.
fn claim_error<E>(error: Error<E>) -> ClaimError {
    match error {
        Error::Status(status) => ClaimError::Denied(status.raw()),
        Error::TimedOut => ClaimError::TimedOut,
        Error::ChannelBusy => ClaimError::Busy,
        Error::Doorbell(_) | Error::ChannelError | Error::Protocol(_) => ClaimError::Failed,
    }
}

/// How a failed exchange reads through the pad applier.
fn pad_error<E>(error: Error<E>) -> PadError {
    match error {
        Error::Status(status) => PadError::Denied(status.raw()),
        Error::TimedOut => PadError::TimedOut,
        Error::ChannelBusy => PadError::ApplierBusy,
        Error::Doorbell(_) | Error::ChannelError | Error::Protocol(_) => PadError::Failed,
    }
}

impl<R: Region, D: Doorbell> ClaimBackend for ScmiClaims<'_, R, D> {
    fn clock_enable(&mut self, key: ClockKey) -> Result<(), ClaimError> {
        self.claim(|client, expired| client.blocking_clock_enable(ClockId(key.0), expired))
    }

    fn clock_disable(&mut self, key: ClockKey) -> Result<(), ClaimError> {
        self.claim(|client, expired| client.blocking_clock_disable(ClockId(key.0), expired))
    }
}

impl<R: Region, D: Doorbell> PadApplier for ScmiClaims<'_, R, D> {
    /// Route the pad with `PINCTRL_SETTINGS_CONFIGURE`: pad control (read
    /// first with `PINCTRL_SETTINGS_GET` when the settings touch only some of
    /// its bits), input select, then the mux, under one deadline.
    ///
    /// A refusal is [`PadError::Denied`] with the SCMI status; the pairs before
    /// the refused message stay applied.
    unsafe fn apply(
        &mut self,
        _pad: PadId,
        mux: Mux,
        configs: &[PinConfig],
    ) -> Result<(), PadError> {
        let layout = self.iomuxc.ok_or(PadError::NoApplier)?;
        let route = iomuxc::Route::new(&layout, mux, configs)?;
        self.with_client(|client, expired| {
            let current = match route.control {
                Some(_) => client.blocking_pin_setting(route.pin, iomuxc::CONFIG, &mut *expired)?,
                None => 0,
            };
            let (pairs, len) = route.pairs(current);
            client.blocking_pin_configure(route.pin, &pairs[..len], expired)
        })
        .ok_or(PadError::ApplierBusy)?
        .map_err(pad_error)
    }
}

/// User code's view of a [`SharedClient`]: the async platform-management
/// providers.
///
/// Each request leases the client, so a request made while the claim seam is
/// mid-exchange is [`Error::ChannelBusy`] and can be retried.
pub struct ScmiPlatform<'a, R, D> {
    shared: &'a SharedClient<R, D>,
}

impl<'a, R, D> ScmiPlatform<'a, R, D> {
    /// The shared client this handle leases from.
    pub const fn shared(&self) -> &'a SharedClient<R, D> {
        self.shared
    }

    fn lease(&self) -> Result<Lease<'a, R, D>, Error<D::Error>>
    where
        D: Doorbell,
    {
        self.shared.lease().ok_or(Error::ChannelBusy)
    }
}

impl<R, D> ClockProvider for ScmiPlatform<'_, R, D>
where
    R: Region + MaybeSend,
    D: Doorbell + MaybeSend,
{
    type Error = Error<D::Error>;

    async fn enable(&mut self, id: ClockId) -> Result<(), Self::Error> {
        ClockProvider::enable(&mut *self.lease()?, id).await
    }

    async fn disable(&mut self, id: ClockId) -> Result<(), Self::Error> {
        ClockProvider::disable(&mut *self.lease()?, id).await
    }

    async fn set_rate(&mut self, id: ClockId, hz: u64) -> Result<(), Self::Error> {
        self.lease()?.set_rate(id, hz).await
    }

    async fn rate(&mut self, id: ClockId) -> Result<u64, Self::Error> {
        self.lease()?.rate(id).await
    }
}

impl<R, D> PinctrlProvider for ScmiPlatform<'_, R, D>
where
    R: Region + MaybeSend,
    D: Doorbell + MaybeSend,
{
    type Error = Error<D::Error>;

    async fn set_function(&mut self, pin: PinId, function: FunctionId) -> Result<(), Self::Error> {
        self.lease()?.set_function(pin, function).await
    }

    async fn set_config(
        &mut self,
        pin: PinId,
        configs: &[consortium_hal::pmi::PinConfig],
    ) -> Result<(), Self::Error> {
        self.lease()?.set_config(pin, configs).await
    }
}

impl<R, D> PowerProvider for ScmiPlatform<'_, R, D>
where
    R: Region + MaybeSend,
    D: Doorbell + MaybeSend,
{
    type Error = Error<D::Error>;

    async fn set_state(&mut self, id: PowerDomainId, state: PowerState) -> Result<(), Self::Error> {
        self.lease()?.set_state(id, state).await
    }

    async fn state(&mut self, id: PowerDomainId) -> Result<PowerState, Self::Error> {
        self.lease()?.state(id).await
    }
}

impl<R, D> ResetProvider for ScmiPlatform<'_, R, D>
where
    R: Region + MaybeSend,
    D: Doorbell + MaybeSend,
{
    type Error = Error<D::Error>;

    async fn assert(&mut self, id: ResetId) -> Result<(), Self::Error> {
        self.lease()?.assert(id).await
    }

    async fn deassert(&mut self, id: ResetId) -> Result<(), Self::Error> {
        self.lease()?.deassert(id).await
    }

    async fn reset(&mut self, id: ResetId) -> Result<(), Self::Error> {
        self.lease()?.reset(id).await
    }
}
