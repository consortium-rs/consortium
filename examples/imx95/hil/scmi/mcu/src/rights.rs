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

//! `HIL S2`: what the System Manager lets agent `M7` do, against what the
//! FRDM's `mx95frdmrpmsg` configuration says it should.
//!
//! The expectations come from the agent's permission tables, which imx-sm's
//! `configtool.pl` generates from `configs/other/mx95frdmrpmsg.cfg`:
//! clock rights on CAN1, LPTMR1/2, LPUART3, M7SYSTICK, MQS2, PDM, SAI3 and
//! TSTMR2 only; pin rights on `GPIO_IO14`/`GPIO_IO15` only; and, from the
//! `# Resources` list, which blocks the M7's TRDC domain may reach (LPUART3 yes,
//! LPUART1 and LPI2C1 no, as the 2026-12-05 LPI2C1 fault showed). Each probe
//! leaves the platform as it found it:
//!
//! - **Clocks:** `CLOCK_GET_PERMISSIONS` (read only) on two granted and two
//!   denied roots; then the rights are used: LPUART3's root is enabled, its rate
//!   read, and disabled again, and enabling LPI2C1's root must be refused.
//! - **Pins:** `PINCTRL_REQUEST`, which the System Manager answers from the
//!   permission table alone (it takes no lock), on one granted and one denied
//!   pad; a granted request is released.
//! - **Peripherals:** one read of each block's `VERID` with precise data bus
//!   faults ignored (see [`probe`]), so a denied block reports a bus error
//!   instead of faulting the core. LPUART3 is read while its clock is enabled.
//!
//! The verdict is one `HIL S2 PASS`/`FAIL` line; the `HWCHK-SCMI rights` lines
//! carry each result.

use core::arch::asm;

use consortium_hal_imx9::hal::pmi::{ClockId, ClockProvider};
use consortium_pmi_scmi::{Client, Error, ProtocolId, Status};
use embassy_time::with_timeout;

use crate::scmi::{Bell, REPLY_TIMEOUT};

type Agent = Client<consortium_core::UncachedRegion, Bell>;

/// `CLOCK_GET_PERMISSIONS`.
const CLOCK_GET_PERMISSIONS: u8 = 0xF;
/// `CLOCK_GET_PERMISSIONS` bits: enable (31), parent (30), rate (29).
const CLOCK_PERM_ALL: u32 = 0xE000_0000;
/// `PINCTRL_REQUEST` and `PINCTRL_RELEASE`.
const PINCTRL_REQUEST: u8 = 0x7;
const PINCTRL_RELEASE: u8 = 0x8;
/// The request's selector: a pin, not a group.
const SELECT_PIN: u32 = 0;

/// imx-sm `DEV_SM_CLK_*` roots (`devices/MIMX95/sm/dev_sm_clock.h`).
const CLK_CAN1: u32 = 44;
const CLK_LPI2C1: u32 = 47;
const CLK_LPUART1: u32 = 52;
const CLK_LPUART3: u32 = 142;
/// imx-sm `DEV_SM_PIN_*` pads (`devices/MIMX95/sm/dev_sm_pin.h`).
const PIN_GPIO_IO14: u32 = 18;
const PIN_UART1_RXD: u32 = 116;
/// M7 addresses (NXP `MIMX9596_cm7_COMMON.h` `*_BASE`); `VERID` is at 0.
const LPUART3_BASE: usize = 0x4257_0000;
const LPUART1_BASE: usize = 0x4438_0000;
const LPI2C1_BASE: usize = 0x4434_0000;

/// Run every probe over `agent` and log the `HIL S2` verdict.
pub async fn run(agent: &mut Agent) {
    let mut failed = 0u32;
    let mut check = |ok: bool| {
        if !ok {
            failed += 1;
        }
    };

    for (name, id, expected) in [
        ("LPUART3", CLK_LPUART3, CLOCK_PERM_ALL),
        ("CAN1", CLK_CAN1, CLOCK_PERM_ALL),
        ("LPI2C1", CLK_LPI2C1, 0),
        ("LPUART1", CLK_LPUART1, 0),
    ] {
        check(clock_permissions(agent, name, id, expected).await);
    }

    // Use the rights: LPUART3's root on, its rate, the block readable while it
    // is on, then the root back off. A denied enable changes nothing.
    let enabled = expect_ok(
        "clock enable",
        "LPUART3",
        timed(agent.enable(ClockId(CLK_LPUART3))).await,
    );
    check(enabled);
    if enabled {
        match timed(agent.rate(ClockId(CLK_LPUART3))).await {
            Ok(hz) => defmt::info!("HWCHK-SCMI rights clock rate LPUART3 = {=u64} Hz", hz),
            Err(e) => {
                defmt::error!("HWCHK-SCMI rights FAIL clock rate LPUART3: {}", e);
                check(false);
            }
        }
        check(peripheral("LPUART3", LPUART3_BASE, true));
        check(expect_ok(
            "clock disable",
            "LPUART3",
            timed(agent.disable(ClockId(CLK_LPUART3))).await,
        ));
    }
    check(expect_denied(
        "clock enable",
        "LPI2C1",
        timed(agent.enable(ClockId(CLK_LPI2C1))).await,
    ));

    check(pin_request(agent, "GPIO_IO14", PIN_GPIO_IO14, true).await);
    check(pin_request(agent, "UART1_RXD", PIN_UART1_RXD, false).await);

    // Denied blocks last: if a probe ever faults instead of reporting, the
    // granted results above are already in the ring.
    check(peripheral("LPUART1", LPUART1_BASE, false));
    check(peripheral("LPI2C1", LPI2C1_BASE, false));

    if failed == 0 {
        defmt::info!(
            "HIL S2 PASS SCMI rights match mx95frdmrpmsg: clocks, pins and peripherals as configured"
        );
    } else {
        defmt::error!(
            "HIL S2 FAIL SCMI rights: {=u32} result(s) differ from mx95frdmrpmsg",
            failed
        );
    }
}

/// `fut` with [`REPLY_TIMEOUT`], a missed deadline reported as [`Error::TimedOut`].
async fn timed<T>(
    fut: impl Future<Output = Result<T, Error<<Bell as consortium_core::Doorbell>::Error>>>,
) -> Result<T, Error<<Bell as consortium_core::Doorbell>::Error>> {
    with_timeout(REPLY_TIMEOUT, fut)
        .await
        .unwrap_or(Err(Error::TimedOut))
}

/// Log `result` as an action that must succeed.
fn expect_ok<E: defmt::Format>(what: &str, name: &str, result: Result<(), E>) -> bool {
    match result {
        Ok(()) => {
            defmt::info!(
                "HWCHK-SCMI rights {=str} {=str}: allowed, as configured",
                what,
                name
            );
            true
        }
        Err(e) => {
            defmt::error!(
                "HWCHK-SCMI rights FAIL {=str} {=str}: {}, expected success",
                what,
                name,
                e
            );
            false
        }
    }
}

/// Log `result` as an action that must come back `Denied`.
fn expect_denied<E: defmt::Format>(what: &str, name: &str, result: Result<(), Error<E>>) -> bool {
    match result {
        Err(Error::Status(Status::Denied)) => {
            defmt::info!(
                "HWCHK-SCMI rights {=str} {=str}: denied, as configured",
                what,
                name
            );
            true
        }
        Ok(()) => {
            defmt::error!(
                "HWCHK-SCMI rights FAIL {=str} {=str}: allowed, expected Denied",
                what,
                name
            );
            false
        }
        Err(e) => {
            defmt::error!(
                "HWCHK-SCMI rights FAIL {=str} {=str}: {}, expected Denied",
                what,
                name,
                e
            );
            false
        }
    }
}

/// `CLOCK_GET_PERMISSIONS` for root `id`, compared with `expected`.
async fn clock_permissions(agent: &mut Agent, name: &str, id: u32, expected: u32) -> bool {
    let mut out = [0u8; 4];
    let result = timed(agent.call(
        ProtocolId::CLOCK,
        CLOCK_GET_PERMISSIONS,
        &id.to_le_bytes(),
        &mut out,
    ))
    .await;
    match result {
        Ok(4) => {
            let permissions = u32::from_le_bytes(out);
            let ok = permissions == expected;
            if ok {
                defmt::info!(
                    "HWCHK-SCMI rights clock {=str} ({=u32}) permissions {=u32:#010x}, as configured",
                    name,
                    id,
                    permissions
                );
            } else {
                defmt::error!(
                    "HWCHK-SCMI rights FAIL clock {=str} ({=u32}) permissions {=u32:#010x}, expected {=u32:#010x}",
                    name,
                    id,
                    permissions,
                    expected
                );
            }
            ok
        }
        Ok(len) => {
            defmt::error!(
                "HWCHK-SCMI rights FAIL clock {=str}: {=usize} return bytes, expected 4",
                name,
                len
            );
            false
        }
        Err(e) => {
            defmt::error!(
                "HWCHK-SCMI rights FAIL clock {=str} permissions: {}",
                name,
                e
            );
            false
        }
    }
}

/// `PINCTRL_REQUEST` for pad `id`; a granted request is released again.
async fn pin_request(agent: &mut Agent, name: &str, id: u32, granted: bool) -> bool {
    let mut request = [0u8; 8];
    request[..4].copy_from_slice(&id.to_le_bytes());
    request[4..].copy_from_slice(&SELECT_PIN.to_le_bytes());
    let result = timed(agent.call(ProtocolId::PINCTRL, PINCTRL_REQUEST, &request, &mut [])).await;
    let got = result.is_ok();
    let ok = if granted {
        expect_ok("pin request", name, result.map(|_| ()))
    } else {
        expect_denied("pin request", name, result.map(|_| ()))
    };
    if got {
        if let Err(e) =
            timed(agent.call(ProtocolId::PINCTRL, PINCTRL_RELEASE, &request, &mut [])).await
        {
            defmt::error!("HWCHK-SCMI rights FAIL pin release {=str}: {}", name, e);
            return false;
        }
    }
    ok
}

/// Read `base` (a block's `VERID`) and compare reachability with `granted`.
fn peripheral(name: &str, base: usize, granted: bool) -> bool {
    defmt::info!(
        "HWCHK-SCMI rights probing {=str} at {=usize:#010x}",
        name,
        base
    );
    match (probe(base), granted) {
        (Ok(verid), true) => {
            defmt::info!(
                "HWCHK-SCMI rights peripheral {=str}: readable, VERID {=u32:#010x}, as configured",
                name,
                verid
            );
            true
        }
        (Err((cfsr, bfar)), false) => {
            defmt::info!(
                "HWCHK-SCMI rights peripheral {=str}: bus error (cfsr {=u32:#010x} bfar {=u32:#010x}), denied as configured",
                name,
                cfsr,
                bfar
            );
            true
        }
        (Ok(verid), false) => {
            defmt::error!(
                "HWCHK-SCMI rights FAIL peripheral {=str}: readable (VERID {=u32:#010x}), expected denied",
                name,
                verid
            );
            false
        }
        (Err((cfsr, bfar)), true) => {
            defmt::error!(
                "HWCHK-SCMI rights FAIL peripheral {=str}: bus error (cfsr {=u32:#010x} bfar {=u32:#010x}), expected readable",
                name,
                cfsr,
                bfar
            );
            false
        }
    }
}

/// Read one word at `addr` with precise data bus faults ignored.
///
/// ARMv7-M lets code at priority −1 ignore precise data bus faults when
/// `CCR.BFHFNMIGN` is set: the load completes (with an unknown value) and the
/// fault is only recorded in `BFSR`/`BFAR`. `FAULTMASK` raises this code to −1
/// for the one load. A Cortex-M7 load is always a precise fault, so a block the
/// M7's TRDC domain may not reach shows up as `Err((CFSR, BFAR))`.
fn probe(addr: usize) -> Result<u32, (u32, u32)> {
    const CCR: *mut u32 = 0xE000_ED14 as *mut u32;
    const CFSR: *mut u32 = 0xE000_ED28 as *mut u32;
    const BFAR: *const u32 = 0xE000_ED38 as *const u32;
    const BFHFNMIGN: u32 = 1 << 8;
    const BFSR: u32 = 0xFF00;

    // SAFETY: CCR, CFSR and BFAR are architected System Control Space registers
    // (ARMv7-M ARM B3.2); the BFSR bits are write-one-to-clear. `addr` is a
    // word-aligned peripheral register whose read has no side effect (`VERID`),
    // and with BFHFNMIGN set at FAULTMASK priority a bus error on it is
    // recorded rather than taken. CCR is restored before FAULTMASK's effect on
    // later code matters, and nothing else runs between `cpsid f` and `cpsie f`.
    unsafe {
        CFSR.write_volatile(BFSR);
        let ccr = CCR.read_volatile();
        CCR.write_volatile(ccr | BFHFNMIGN);
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        asm!("cpsid f", options(nostack, preserves_flags));
        let value = (addr as *const u32).read_volatile();
        cortex_m::asm::dsb();
        asm!("cpsie f", options(nostack, preserves_flags));
        CCR.write_volatile(ccr);
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        let cfsr = CFSR.read_volatile();
        if cfsr & BFSR == 0 {
            Ok(value)
        } else {
            let bfar = BFAR.read_volatile();
            CFSR.write_volatile(cfsr & BFSR);
            Err((cfsr, bfar))
        }
    }
}
