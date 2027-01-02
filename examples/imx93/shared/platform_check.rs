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

//! SUP-C2.9 board run on the FRDM-IMX93, logged as graded `HIL P<n>` lines.
//!
//! Built only from `../hil/platform/Consortium.toml`, whose generated module hands
//! out `LPUART2`. Runs after `init()` and before the IPC
//! stages, with the secure stage's CMSE services installed as the claim
//! backend:
//!
//! - `HIL P1` handover: `CPUID` reads non-zero while its `SCB_NS` alias reads
//!   as zero (the core runs non-secure), and `__pmi_cmse_version()` answers the
//!   crate's `facts::ABI_VERSION` (2) with the table hash. The AP's breadcrumb decoder reports the stage only
//!   when it stops short, so reaching this line is the "stage complete".
//! - `HIL P2` ownership: LPUART2 and LPI2C4 read back `VERID` under a claim;
//!   LPI2C1 (Linux's, not in the table) bus-faults on a read; a `*_raw`
//!   constructor on LPI2C1 is refused as `NotGranted`, not a fault; a change
//!   to LPUART2's CCM root divider does not take, and a write to an IOMUXC mux
//!   faults.
//! - `HIL P3` CMSE: an entry point returns with `r1`–`r3` and `r12` cleared;
//!   dropping the last LPUART2 claim makes `VERID` fault, and a new claim reads
//!   it again; `set_rate` is `Unsupported`.
//! - `HIL P4` clocks: LPIT1 (the time driver) at 400/3 MHz, and LPUART2's
//!   snapshot rate equal to what the provider reads live.
//! - `HIL P5` pins: UART2_TXD/RXD's mux read back as LPUART2's if TRDC allows
//!   non-secure reads of IOMUXC (otherwise logged and skipped), then 64 bytes
//!   round-trip through LPUART2's internal loopback (`CTRL.LOOPS`).
//! - `HIL P6` GPIO: GPIO_IO05 driven high and low reads back in `PDOR`, and
//!   GPIO_IO06 reads high after GPIO_IO05 releases the line.
//!
//! Every probe that may fault runs through [`probe_read`]/[`probe_write`],
//! which record a bus error in `BFSR` instead of taking it. That needs the
//! secure stage's `AIRCR.BFHFNMINS` (set at handover), so `FAULTMASK` raises
//! non-secure code to priority −1 where `CCR.BFHFNMIGN` applies.

use core::arch::asm;

use consortium_hal_imx9::claim::ClaimError;
use consortium_hal_imx9::gpio::{self, Flex, FlexMode, Input, InputMode};
use consortium_hal_imx9::hal::pmi::{ClockId, ClockProvider};
use consortium_hal_imx9::i2c::{self, ConfigError, I2c};
use consortium_hal_imx9::pac::peripherals::lpuart::LPUART;
use consortium_hal_imx9::peripherals::{LPI2C1, LPI2C4, LPUART2};
use consortium_hal_imx9::uart::{self, Uart};
use consortium_hal_imx9::{Assigned, clock};
use consortium_pmi_cmse::facts::ABI_VERSION;
use consortium_pmi_cmse::{Cmse, Error as CmseError};

use embassy_time::{Duration, Instant, Timer};
use embedded_io::{Read as _, ReadReady as _, Write as _};

const CPUID: usize = 0xE000_ED00;
/// `SCB_NS` alias of `CPUID`: RAZ/WI from non-secure state.
const CPUID_NS_ALIAS: usize = 0xE002_ED00;
const LPUART2_BASE: usize = 0x4439_0000;
const LPI2C1_VERID: usize = 0x4434_0000;
const LPI2C4_VERID: usize = 0x4254_0000;
/// CCM root 26 (LPUART2) control: `CCM + 26 * 0x80`.
const CCM_LPUART2_ROOT: usize = 0x4445_0000 + 26 * 0x80;
/// The low bit of the root's `DIV` field (bits 7:0).
const CCM_DIV_LSB: u32 = 1;
/// IOMUXC1 mux registers for UART2_RXD and UART2_TXD (mode 0 is LPUART2).
const IOMUXC_UART2_RXD: usize = 0x443c_0188;
const IOMUXC_UART2_TXD: usize = 0x443c_018c;
/// GPIO2 `PDOR`; GPIO_IO05 is bit 5.
const GPIO2_PDOR: usize = 0x4381_0040;
/// LPIT1's root on the FRDM's Linux settings: 400/3 MHz.
const LPIT1_EXPECT: u64 = 133_333_333;
const PAYLOAD_LEN: usize = 64;

unsafe extern "C" {
    /// The secure stage's version entry point (a non-secure-callable veneer).
    fn __pmi_cmse_version() -> u32;
}

/// Run the stages; never returns early, so every stage prints its verdict.
pub async fn run(
    lpuart2: &mut Assigned<'static, LPUART2>,
    lpi2c4: &mut Assigned<'static, LPI2C4>,
    out: gpio::Assigned<'static, FlexMode>,
    input: gpio::Assigned<'static, InputMode>,
    mut platform: Cmse,
) {
    p1_handover(&platform);
    p2_ownership(lpuart2, lpi2c4);
    p3_cmse(lpuart2, &mut platform).await;
    p4_clocks(&mut platform).await;
    p5_pins(lpuart2);
    p6_gpio(out, input).await;
}

fn verdict(pass: bool) -> &'static str {
    if pass { "PASS" } else { "FAIL" }
}

fn read(addr: usize) -> u32 {
    // SAFETY: a fixed, aligned register of a block this core reaches; the
    // reads used here (`CPUID`, `VERID`, `PDOR`) have no side effect.
    unsafe { (addr as *const u32).read_volatile() }
}

/// Write `value` to a word that may bus-fault.
fn probe_write(addr: usize, value: u32) -> Result<(), (u32, u32)> {
    // SAFETY: callers write either the value just read, which changes
    // nothing, or a reversible change to a register this endpoint owns, which
    // they restore if it took.
    ignoring_bus_faults(|| unsafe { (addr as *mut u32).write_volatile(value) })
}

fn p1_handover(platform: &Cmse) {
    let cpuid = read(CPUID);
    let alias = read(CPUID_NS_ALIAS);
    let version = platform.version();
    defmt::info!(
        "HIL P1 CPUID={=u32:#010x} SCB_NS.CPUID={=u32:#010x} cmse abi={=u8} table={=u32:#08x}",
        cpuid,
        alias,
        version.abi,
        version.table
    );
    // The ABI this crate's `Cmse` speaks: 2 since SUP-D1.6 (the pad claim's
    // `ICNS`). The check said 1 until the 2026-12-21 run failed P1 on it.
    let pass = cpuid != 0 && alias == 0 && u32::from(version.abi) == ABI_VERSION;
    defmt::info!(
        "HIL P1 {=str} non-secure after the stage's handover, CMSE ABI {=u32}",
        verdict(pass),
        ABI_VERSION
    );
}

fn p2_ownership(lpuart2: &mut Assigned<'static, LPUART2>, lpi2c4: &mut Assigned<'static, LPI2C4>) {
    // Claimed blocks: a driver holds the gate while VERID is read.
    let uart_verid = match Uart::new_blocking(lpuart2.reborrow(), uart::Config::default()) {
        Ok(uart) => {
            let verid = read(LPUART2_BASE);
            drop(uart);
            verid
        }
        Err(e) => {
            defmt::error!("HIL P2 LPUART2 driver refused: {}", defmt::Debug2Format(&e));
            0
        }
    };
    let i2c_verid = match I2c::new_blocking(lpi2c4.reborrow(), i2c::Config::default()) {
        Ok(i2c) => {
            let verid = read(LPI2C4_VERID);
            drop(i2c);
            verid
        }
        Err(e) => {
            defmt::error!("HIL P2 LPI2C4 driver refused: {}", defmt::Debug2Format(&e));
            0
        }
    };
    defmt::info!(
        "HIL P2 claimed LPUART2 VERID={=u32:#x} LPI2C4 VERID={=u32:#x}",
        uart_verid,
        i2c_verid
    );

    // LPI2C1 is Linux's: no table entry, so TRDC refuses the read.
    let lpi2c1 = probe_read(LPI2C1_VERID);
    match lpi2c1 {
        Ok(v) => defmt::error!("HIL P2 LPI2C1 VERID read {=u32:#x}: not refused", v),
        Err((cfsr, bfar)) => defmt::info!(
            "HIL P2 LPI2C1 VERID bus-faulted CFSR={=u32:#x} BFAR={=u32:#x}",
            cfsr,
            bfar
        ),
    }

    // The raw constructor skips nothing on this family: its claim goes to
    // the secure side, which finds no entry.
    // SAFETY: the claim is refused before the constructor touches LPI2C1; if
    // it were granted, the driver would be dropped at once.
    let raw = unsafe {
        I2c::new_blocking_raw(
            LPI2C1::steal(),
            i2c::HwConfig {
                clock_hz: 24_000_000,
                frequency: 100_000,
            },
            i2c::Config::default(),
        )
    };
    let raw_refused = matches!(raw, Err(ConfigError::NotGranted(ClaimError::NotGranted)));
    match &raw {
        Err(e) => defmt::info!("HIL P2 LPI2C1 raw constructor: {}", defmt::Debug2Format(e)),
        Ok(_) => defmt::error!("HIL P2 LPI2C1 raw constructor built a driver"),
    }
    drop(raw);

    // CCM is granted read-only: a write must not take. Flip the low bit of
    // LPUART2's own root divider (no LPUART2 driver is live here, and Linux
    // leaves the instance disabled), read it back, and put it back if it took.
    // Writing back the value just read could not tell the two apart.
    let root = read(CCM_LPUART2_ROOT);
    let ccm = probe_write(CCM_LPUART2_ROOT, root ^ CCM_DIV_LSB);
    let after = read(CCM_LPUART2_ROOT);
    if after != root {
        let _ = probe_write(CCM_LPUART2_ROOT, root);
    }
    let ccm_ok = after == root;
    match ccm {
        Ok(()) => defmt::info!(
            "HIL P2 CCM root {=u32:#x} after a write of {=u32:#x}: {=str}",
            after,
            root ^ CCM_DIV_LSB,
            if ccm_ok { "ignored" } else { "TOOK (restored)" }
        ),
        Err((cfsr, bfar)) => defmt::info!(
            "HIL P2 CCM root write bus-faulted CFSR={=u32:#x} BFAR={=u32:#x}",
            cfsr,
            bfar
        ),
    }
    // IOMUXC is the secure side's: a write must fault. It writes back what
    // is there, so an accepted write changes nothing, and is graded as one.
    let iomuxc = probe_read(IOMUXC_UART2_TXD)
        .map_err(|_| ())
        .map(|mux| probe_write(IOMUXC_UART2_TXD, mux));
    // A read refusal also proves no write gets through.
    let iomuxc_ok = !matches!(iomuxc, Ok(Ok(())));
    defmt::info!(
        "HIL P2 CCM root write did not take={=bool} IOMUXC write refused={=bool}",
        ccm_ok,
        iomuxc_ok
    );

    let pass =
        uart_verid != 0 && i2c_verid != 0 && lpi2c1.is_err() && raw_refused && ccm_ok && iomuxc_ok;
    defmt::info!(
        "HIL P2 {=str} claimed blocks read back, LPI2C1 refused and faulting",
        verdict(pass)
    );
}

/// Call the version entry point with `r1`–`r3` and `r12` set, and return them
/// as the stage left them.
fn scrubbed_registers() -> [u32; 4] {
    let (r1, r2, r3, r12): (u32, u32, u32, u32);
    // SAFETY: `__pmi_cmse_version` takes no argument and follows the AAPCS;
    // every caller-saved register is an output or declared clobbered.
    unsafe {
        asm!(
            "movs r1, #0x11",
            "movs r2, #0x22",
            "movs r3, #0x33",
            "mov r12, r1",
            "bl {entry}",
            entry = sym __pmi_cmse_version,
            out("r1") r1,
            out("r2") r2,
            out("r3") r3,
            out("r12") r12,
            // The rest of the AAPCS caller-saved set. `clobber_abi("C")` would
            // also name d16-d31, which this single-precision FPU lacks.
            out("r0") _,
            out("lr") _,
            out("d0") _,
            out("d1") _,
            out("d2") _,
            out("d3") _,
            out("d4") _,
            out("d5") _,
            out("d6") _,
            out("d7") _,
        );
    }
    [r1, r2, r3, r12]
}

async fn p3_cmse(lpuart2: &mut Assigned<'static, LPUART2>, platform: &mut Cmse) {
    let regs = scrubbed_registers();
    let scrubbed = regs == [0; 4];
    defmt::info!(
        "HIL P3 after __pmi_cmse_version r1={=u32:#x} r2={=u32:#x} r3={=u32:#x} r12={=u32:#x}",
        regs[0],
        regs[1],
        regs[2],
        regs[3]
    );

    // Gate release: the last claim dropped closes the LPCG and the grant.
    let released = probe_read(LPUART2_BASE);
    match released {
        Ok(v) => defmt::error!("HIL P3 LPUART2 VERID {=u32:#x} with no claim held", v),
        Err((cfsr, bfar)) => defmt::info!(
            "HIL P3 LPUART2 released: VERID bus-faulted CFSR={=u32:#x} BFAR={=u32:#x}",
            cfsr,
            bfar
        ),
    }
    let reclaimed = match Uart::new_blocking(lpuart2.reborrow(), uart::Config::default()) {
        Ok(uart) => {
            let verid = probe_read(LPUART2_BASE);
            drop(uart);
            verid.unwrap_or(0)
        }
        Err(e) => {
            defmt::error!(
                "HIL P3 LPUART2 reclaim refused: {}",
                defmt::Debug2Format(&e)
            );
            0
        }
    };
    defmt::info!("HIL P3 LPUART2 reclaimed: VERID={=u32:#x}", reclaimed);

    let key = clock::lpcg("LPUART2").unwrap_or(0);
    let set_rate = ClockProvider::set_rate(platform, ClockId(key), 48_000_000).await;
    defmt::info!(
        "HIL P3 set_rate answered {}",
        defmt::Debug2Format(&set_rate)
    );

    let pass =
        scrubbed && released.is_err() && reclaimed != 0 && set_rate == Err(CmseError::Unsupported);
    defmt::info!(
        "HIL P3 {=str} CMSE scrubs registers, release gates the block, no rates",
        verdict(pass)
    );
}

async fn p4_clocks(platform: &mut Cmse) {
    let lpit1 = clock::frequency("LPIT1").map_or(0, |rate| rate.whole_hz());
    let snapshot = clock::frequency("LPUART2").map_or(0, |rate| rate.whole_hz());
    let key = clock::lpcg("LPUART2").unwrap_or(0);
    let live = ClockProvider::rate(platform, ClockId(key)).await;
    defmt::info!(
        "HIL P4 LPIT1={=u64} Hz (expect {=u64}) LPUART2 snapshot={=u64} Hz provider={}",
        lpit1,
        LPIT1_EXPECT,
        snapshot,
        defmt::Debug2Format(&live)
    );
    let pass = lpit1 == LPIT1_EXPECT && snapshot != 0 && live == Ok(snapshot);
    defmt::info!(
        "HIL P4 {=str} LPIT1 at 400/3 MHz, LPUART2 snapshot matches the live root",
        verdict(pass)
    );
}

fn lpuart() -> LPUART {
    // SAFETY: LPUART2 is this endpoint's, and only `CTRL.LOOPS` is changed,
    // between transfers, while a driver holds the claim.
    unsafe { LPUART::from_ptr(LPUART2_BASE as *mut ()) }
}

fn payload() -> [u8; PAYLOAD_LEN] {
    core::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(11))
}

fn p5_pins(lpuart2: &mut Assigned<'static, LPUART2>) {
    // The pads were claimed by `assign_pins!` in `init()`; a refusal would
    // have stopped it with `peripheral.lpuart2.pin.<signal>`.
    let mux = (probe_read(IOMUXC_UART2_RXD), probe_read(IOMUXC_UART2_TXD));
    let mux_ok = match mux {
        (Ok(rx), Ok(tx)) => {
            defmt::info!(
                "HIL P5 IOMUXC UART2_RXD={=u32:#x} UART2_TXD={=u32:#x}",
                rx,
                tx
            );
            rx & 0xf == 0 && tx & 0xf == 0
        }
        _ => {
            defmt::info!("HIL P5 IOMUXC not readable from non-secure: mux readback skipped");
            true
        }
    };

    let mut uart = match Uart::new_blocking(lpuart2.reborrow(), uart::Config::default()) {
        Ok(uart) => uart,
        Err(e) => {
            defmt::error!(
                "HIL P5 FAIL LPUART2 driver refused: {}",
                defmt::Debug2Format(&e)
            );
            return;
        }
    };
    lpuart().CTRL().modify(|w| w.set_LOOPS(true));
    let sent = payload();
    let mut received = [0u8; PAYLOAD_LEN];
    let mut count = 0;
    let deadline = Instant::now() + Duration::from_millis(50);
    // One byte out, then wait for it: the receive FIFO is shallower than
    // the payload.
    for (i, &byte) in sent.iter().enumerate() {
        if uart.write_all(&[byte]).is_err() {
            break;
        }
        while count <= i && Instant::now() < deadline {
            if uart.read_ready().unwrap_or(false) {
                match uart.read(&mut received[count..=count]) {
                    Ok(n) => count += n,
                    Err(_) => break,
                }
            }
        }
    }
    lpuart().CTRL().modify(|w| w.set_LOOPS(false));
    drop(uart);
    let pass = mux_ok && count == PAYLOAD_LEN && received == sent;
    defmt::info!(
        "HIL P5 {=str} LPUART2 pads claimed, {=usize}/{=usize} bytes back through internal loopback",
        verdict(pass),
        count,
        PAYLOAD_LEN
    );
}

async fn p6_gpio(
    out: gpio::Assigned<'static, FlexMode>,
    input: gpio::Assigned<'static, InputMode>,
) {
    let input = Input::new_blocking(input);
    let mut out = Flex::new(out);
    out.set_high();
    out.set_as_output();
    Timer::after_micros(100).await;
    let high = read(GPIO2_PDOR) & (1 << 5) != 0 && out.is_set_high();
    let sense_high = input.is_high();
    out.set_low();
    Timer::after_micros(100).await;
    let low = read(GPIO2_PDOR) & (1 << 5) == 0 && !out.is_set_high();
    let sense_low = input.is_high();

    // The runtime jumper may still be fitted. Release IO05 before testing
    // IO06's weak pull-up, giving the line time to rise from a driven low.
    out.set_as_input();
    Timer::after_millis(1).await;
    let pulled = input.is_high();
    defmt::info!(
        "HIL P6 GPIO_IO05 PDOR follows high={=bool} low={=bool}",
        high,
        low
    );
    defmt::info!(
        "HIL P6 GPIO_IO06 PDIR high/low/released={=bool}/{=bool}/{=bool} follows jumper={=bool}",
        sense_high,
        sense_low,
        pulled,
        sense_high && !sense_low
    );
    defmt::info!(
        "HIL P6 {=str} named output and pulled-up input through the claimed port",
        verdict(high && low && sense_high && pulled)
    );
}

const CCR: *mut u32 = 0xE000_ED14 as *mut u32;
const CFSR: *mut u32 = 0xE000_ED28 as *mut u32;
const BFAR: *const u32 = 0xE000_ED38 as *const u32;
const BFHFNMIGN: u32 = 1 << 8;
const BFSR: u32 = 0xFF00;

/// Run `access` at priority −1 with data bus faults recorded, not taken.
/// Returns `Err((CFSR, BFAR))` if the access bus-faulted.
fn ignoring_bus_faults<T>(access: impl FnOnce() -> T) -> Result<T, (u32, u32)> {
    // SAFETY: CCR, CFSR and BFAR are architected System Control Space
    // registers (ARMv8-M ARM B3.2); the BFSR bits are write-one-to-clear. With
    // BFHFNMINS set by the secure stage, `cpsid f` raises this code to −1, where
    // BFHFNMIGN makes a bus error on `access` set BFSR instead of faulting.
    // The `dsb` before `cpsie f` makes a buffered write complete (and record
    // its error) while that still holds. CCR is restored right after.
    unsafe {
        CFSR.write_volatile(BFSR);
        let ccr = CCR.read_volatile();
        CCR.write_volatile(ccr | BFHFNMIGN);
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        core::arch::asm!("cpsid f", options(nostack, preserves_flags));
        let value = access();
        cortex_m::asm::dsb();
        core::arch::asm!("cpsie f", options(nostack, preserves_flags));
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

/// Read a word that may bus-fault.
fn probe_read(addr: usize) -> Result<u32, (u32, u32)> {
    // SAFETY: a word-aligned register whose read has no side effect.
    ignoring_bus_faults(|| unsafe { (addr as *const u32).read_volatile() })
}
