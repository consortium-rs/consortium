// Copyright 2026 Ethan Wu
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

//! FRDM-i.MX95 IRQSTEER check (P2.7), logged as `HWCHK-IRQ` lines.
//!
//! Three steps, each logged before it touches a block, so a BusFault from a
//! System Manager configuration that does not grant the M7 that block is
//! attributed by the last `probe` line before the hardfault report:
//!
//! 1. `probe IRQSTEER`: one read of the block.
//! 2. `steer`: for every output, force two inputs of its group through the
//!    `SET` words, one in each status word, and require that exactly that
//!    output's vector runs and that [`irqsteer::pending`] names exactly that
//!    input. This checks the from-the-top word indexing on every output.
//! 3. `msgintr`: raise MSGINTR1 (source 246) for real and require it to arrive
//!    as input 6 on output 0, which is what the generator's `source - 240`
//!    numbering claims.
//!
//! Each output's handler masks what it saw, releases any forcing, and disables
//! its own NVIC line, so a wrong guess about the register layout costs one
//! entry, not an interrupt storm.

use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use consortium_hal_imx9::hal::line::Steered;
use consortium_hal_imx9::hal::nvic::{self, Irq};
use consortium_hal_imx9::interrupt;
use consortium_hal_imx9::irqsteer::{self, INPUTS_PER_OUTPUT, OUTPUTS};
use embassy_time::Timer;

/// NVIC line of IRQSTEER output 0 on the i.MX 95 CM7.
const FIRST_OUTPUT_LINE: u16 = 224;
/// Positions forced within each output's group: one in its low status word,
/// one in its high one.
const FORCED: [u16; 2] = [3, 60];
/// MSGINTR1, from `MIMX9596_cm7_COMMON.h`. It has no PAC block, so the check
/// writes its registers directly. `MSI[0].MSIIR` sets bit `IBS` of
/// `MSI[0].MSIR`; the source stays asserted until `MSIR` is read.
const MSGINTR1_MSIIR0: usize = 0x4469_0000;
const MSGINTR1_MSIR0: usize = 0x4469_0004;
/// Source 246 in the chip dump, which the generator numbers as input 6.
const MSGINTR1: Steered = Steered {
    input: 246 - 240,
    output: 0,
    line: FIRST_OUTPUT_LINE,
};

/// Entries into any output's vector since the last [`reset`].
static HITS: AtomicU32 = AtomicU32::new(0);
/// The output whose vector ran last.
static OUTPUT: AtomicU8 = AtomicU8::new(u8::MAX);
/// The inputs it found pending, as positions within its group.
static SEEN_LOW: AtomicU32 = AtomicU32::new(0);
static SEEN_HIGH: AtomicU32 = AtomicU32::new(0);
/// `MSIR0` as the handler read (and so cleared) it.
static MSIR: AtomicU32 = AtomicU32::new(0);

fn output_line(output: u8) -> Irq {
    Irq(FIRST_OUTPUT_LINE + u16::from(output))
}

/// Body of every output's vector.
fn on_output(output: u8) {
    nvic::disable(output_line(output));
    let first = u16::from(output) * INPUTS_PER_OUTPUT as u16;
    let mut seen = 0u64;
    for input in irqsteer::pending(output) {
        seen |= 1 << (input - first);
        irqsteer::set_forced(input, false);
        if input == MSGINTR1.input {
            // SAFETY: MSGINTR1's status register; reading it clears the
            // message bits and so drops the source.
            MSIR.store(
                unsafe { read_volatile(MSGINTR1_MSIR0 as *const u32) },
                Ordering::Relaxed,
            );
        }
        irqsteer::disable(Steered {
            input,
            output,
            line: output_line(output).0,
        });
    }
    OUTPUT.store(output, Ordering::Relaxed);
    SEEN_LOW.store(seen as u32, Ordering::Relaxed);
    SEEN_HIGH.store((seen >> 32) as u32, Ordering::Relaxed);
    HITS.fetch_add(1, Ordering::Release);
}

macro_rules! output_vectors {
    ($($name:ident = $output:literal),* $(,)?) => {
        $(
            #[interrupt]
            fn $name() {
                on_output($output);
            }
        )*
    };
}

output_vectors!(
    IRQSTEER_0 = 0,
    IRQSTEER_1 = 1,
    IRQSTEER_2 = 2,
    IRQSTEER_3 = 3,
    IRQSTEER_4 = 4,
    IRQSTEER_5 = 5,
    IRQSTEER_6 = 6,
    IRQSTEER_7 = 7,
    IRQSTEER_8 = 8,
    IRQSTEER_9 = 9,
);

fn reset(line: Steered) {
    HITS.store(0, Ordering::Relaxed);
    OUTPUT.store(u8::MAX, Ordering::Relaxed);
    SEEN_LOW.store(0, Ordering::Relaxed);
    SEEN_HIGH.store(0, Ordering::Relaxed);
    MSIR.store(0, Ordering::Relaxed);
    // An earlier step may have left the output's level latched as pending
    // while its line was disabled.
    nvic::unpend(Irq(line.line));
}

/// What one step observed.
struct Observed {
    hits: u32,
    output: u8,
    seen: u64,
}

impl Observed {
    fn take() -> Self {
        let hits = HITS.load(Ordering::Acquire);
        Self {
            hits,
            output: OUTPUT.load(Ordering::Relaxed),
            seen: u64::from(SEEN_LOW.load(Ordering::Relaxed))
                | (u64::from(SEEN_HIGH.load(Ordering::Relaxed)) << 32),
        }
    }

    /// Exactly one entry, into `line`'s output, with only `line`'s input.
    fn matches(&self, line: Steered) -> bool {
        let position = line.input - u16::from(line.output) * INPUTS_PER_OUTPUT as u16;
        self.hits == 1 && self.output == line.output && self.seen == 1 << position
    }
}

/// Run after the DMA check and before the IPC bring-up.
pub async fn run() {
    defmt::info!("HWCHK-IRQ probe IRQSTEER");
    let stale = irqsteer::pending(0).count();
    defmt::info!("HWCHK-IRQ probe IRQSTEER ok pending0={=usize}", stale);

    let mut steer_pass = 0usize;
    for output in 0..OUTPUTS as u8 {
        for position in FORCED {
            let line = Steered {
                input: u16::from(output) * INPUTS_PER_OUTPUT as u16 + position,
                output,
                line: output_line(output).0,
            };
            reset(line);
            // SAFETY: `output_vectors!` installs every output's vector, and
            // `on_output` masks what it sees and disables its own line.
            unsafe { irqsteer::enable(line) };
            irqsteer::set_forced(line.input, true);
            Timer::after_micros(200).await;
            irqsteer::set_forced(line.input, false);
            irqsteer::disable(line);
            let seen = Observed::take();
            let pass = seen.matches(line);
            steer_pass += usize::from(pass);
            defmt::info!(
                "HWCHK-IRQ steer {=str} out={=u8} line={=u16} forced={=u16} hits={=u32} vector={=u8} seen={=u64:#018x}",
                if pass { "PASS" } else { "FAIL" },
                output,
                line.line,
                line.input,
                seen.hits,
                seen.output,
                seen.seen
            );
        }
    }
    defmt::info!(
        "HWCHK-IRQ steer done {=usize}/{=usize}",
        steer_pass,
        OUTPUTS * FORCED.len()
    );

    defmt::info!("HWCHK-IRQ probe MSGINTR1");
    // SAFETY: MSGINTR1's status register. Reading clears whatever an earlier
    // boot left there, so the step starts from a quiet source.
    let stale = unsafe { read_volatile(MSGINTR1_MSIR0 as *const u32) };
    defmt::info!("HWCHK-IRQ probe MSGINTR1 ok MSIR0={=u32:#x}", stale);
    reset(MSGINTR1);
    // SAFETY: as for the forced steps; output 0's vector reads MSIR0, which
    // drops the source.
    unsafe { irqsteer::enable(MSGINTR1) };
    // SAFETY: MSGINTR1's index register; IBS = 0 sets bit 0 of MSIR0.
    unsafe { write_volatile(MSGINTR1_MSIIR0 as *mut u32, 0) };
    Timer::after_micros(200).await;
    irqsteer::disable(MSGINTR1);
    let seen = Observed::take();
    // SAFETY: as above. Non-zero means the message landed but nothing read it.
    let left = unsafe { read_volatile(MSGINTR1_MSIR0 as *const u32) };
    let msir = MSIR.load(Ordering::Relaxed);
    let pass = seen.matches(MSGINTR1) && msir & 1 != 0 && left == 0;
    defmt::info!(
        "HWCHK-IRQ msgintr {=str} source=246 input={=u16} out={=u8} hits={=u32} vector={=u8} seen={=u64:#018x} MSIR0={=u32:#x} left={=u32:#x}",
        if pass { "PASS" } else { "FAIL" },
        MSGINTR1.input,
        MSGINTR1.output,
        seen.hits,
        seen.output,
        seen.seen,
        msir,
        left
    );
}
