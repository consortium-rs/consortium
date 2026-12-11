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

//! FRDM-i.MX95 IRQSTEER check (SUP-A3), logged as `HWCHK-IRQ` lines.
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
//!    as input 12 on output 0, which is what the generator's `source - 234`
//!    numbering claims.
//! 4. `scan`: with every input unmasked and every output's NVIC line off, write
//!    each MSI channel of MSGINTR1 and MSGINTR2 and report every input whose
//!    status rose. This finds where a message lands if step 3 fails. If nothing
//!    rises anywhere and the register at offset 0 (Linux's `CHANCTRL`, reserved
//!    in the M7 header) reads 0, the check sets its bit 0 and scans MSGINTR1
//!    once more.
//! 5. `ring`: the masks stay open after the scan, and after each of the first
//!    sensor sends [`after_ring`] logs every asserted input. The send rings
//!    MU7 side A (source 244), which stays asserted until Linux's handler
//!    masks it, so the input it lands on is the second data point for the
//!    source numbering.
//!
//! Each output's handler masks what it saw, releases any forcing, and disables
//! its own NVIC line, so a wrong guess about the register layout costs one
//! entry, not an interrupt storm.

use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use consortium_hal_imx9::bind_interrupts;
use consortium_hal_imx9::hal::line::Steered;
use consortium_hal_imx9::hal::nvic::{self, Irq};
use consortium_hal_imx9::interrupt::{self, typelevel::Handler};
use consortium_hal_imx9::irqsteer::{self, INPUTS_PER_OUTPUT, OUTPUTS, WORDS};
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
/// MSGINTR2, the same block at the next window (source 247).
const MSGINTR2_BASE: usize = 0x446A_0000;
const MSGINTR1_BASE: usize = MSGINTR1_MSIIR0;
/// MSI channels per MSGINTR block; channel `n`'s `MSIIR`/`MSIR` pair is at
/// `8n`/`8n + 4`.
const MSI_CHANNELS: usize = 3;
/// The M7's IRQSTEER window, and the registers the scan reads raw. Offset 0
/// is reserved in the M7 header but is the channel control (`CHANCTRL`) in
/// Linux's driver for the same IP.
const IRQSTEER_BASE: usize = 0x4468_0000;
const CHANCTRL: usize = IRQSTEER_BASE;
const MASK: usize = IRQSTEER_BASE + 0x04;
const STATUS: usize = IRQSTEER_BASE + 0xA4;
const MSTRSTAT: usize = IRQSTEER_BASE + 0xF8;
/// Source 246 in the chip dump, which the generator numbers as input 12.
const MSGINTR1: Steered = Steered {
    input: 246 - 234,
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

/// Handler for IRQSTEER output `N`, bound to that output's line below.
struct Output<const N: u8>;

macro_rules! output_vectors {
    ($($name:ident = $output:literal),* $(,)?) => {
        $(
            impl Handler<interrupt::typelevel::$name> for Output<$output> {
                unsafe fn on_interrupt() {
                    on_output($output);
                }
            }
        )*

        bind_interrupts!(
            /// The ten output vectors. No driver takes this binding: the check
            /// drives IRQSTEER through its free functions, so only the vectors
            /// matter.
            #[allow(dead_code)]
            struct OutputIrqs {
                $($name => Output<$output>;)*
            }
        );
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

    scan().await;
}

fn rd(address: usize) -> u32 {
    // SAFETY: an IRQSTEER or MSGINTR register, both of which the probes above
    // showed the M7 can reach; reads of these have no side effect except
    // `MSIR`, which the scan reads on purpose to clear a message.
    unsafe { read_volatile(address as *const u32) }
}

fn wr(address: usize, value: u32) {
    // SAFETY: as for `rd`; the scan writes only masks it restores, an MSI
    // index register, and (once, logged first) `CHANCTRL`.
    unsafe { write_volatile(address as *mut u32, value) }
}

fn status_words() -> [u32; WORDS] {
    core::array::from_fn(|word| rd(STATUS + 4 * word))
}

/// Raise one MSI channel and log every IRQSTEER input whose status rose.
/// Returns how many rose.
async fn scan_one(block: &str, base: usize, channel: usize) -> usize {
    let msiir = base + 8 * channel;
    let msir = msiir + 4;
    let _ = rd(msir);
    let before = status_words();
    wr(msiir, 0);
    Timer::after_micros(200).await;
    let after = status_words();
    let held = rd(msir);
    let mut rose = 0;
    for word in 0..WORDS {
        let mut bits = after[word] & !before[word];
        while bits != 0 {
            let bit = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let input = (WORDS - 1 - word) * 32 + bit;
            rose += 1;
            defmt::info!(
                "HWCHK-IRQ scan {=str} MSI{=usize} rose input={=usize} out={=usize} source={=usize}",
                block,
                channel,
                input,
                input / INPUTS_PER_OUTPUT,
                input + 234
            );
        }
    }
    defmt::info!(
        "HWCHK-IRQ scan {=str} MSI{=usize} done rose={=usize} MSIR={=u32:#x} MSTRSTAT={=u32:#x}",
        block,
        channel,
        rose,
        held,
        rd(MSTRSTAT)
    );
    rose
}

/// Step 4: find where an MSGINTR message lands.
async fn scan() {
    for output in 0..OUTPUTS as u8 {
        nvic::disable(output_line(output));
    }
    for word in 0..WORDS {
        wr(MASK + 4 * word, u32::MAX);
    }
    let asserted = status_words().iter().map(|w| w.count_ones()).sum::<u32>();
    let chanctrl = rd(CHANCTRL);
    defmt::info!(
        "HWCHK-IRQ scan start asserted={=u32} CHANCTRL={=u32:#x} MSTRSTAT={=u32:#x}",
        asserted,
        chanctrl,
        rd(MSTRSTAT)
    );

    let mut rose = 0;
    for channel in 0..MSI_CHANNELS {
        rose += scan_one("MSGINTR1", MSGINTR1_BASE, channel).await;
    }
    defmt::info!("HWCHK-IRQ probe MSGINTR2");
    let _ = rd(MSGINTR2_BASE + 4);
    defmt::info!("HWCHK-IRQ probe MSGINTR2 ok");
    for channel in 0..MSI_CHANNELS {
        rose += scan_one("MSGINTR2", MSGINTR2_BASE, channel).await;
    }
    if rose == 0 && chanctrl & 1 == 0 {
        defmt::info!("HWCHK-IRQ scan setting CHANCTRL bit 0");
        wr(CHANCTRL, chanctrl | 1);
        defmt::info!("HWCHK-IRQ scan CHANCTRL={=u32:#x}", rd(CHANCTRL));
        scan_one("MSGINTR1", MSGINTR1_BASE, 0).await;
        wr(CHANCTRL, chanctrl);
    }

    // The masks stay open for `after_ring`. Every output's NVIC line is off,
    // so an asserted input only sets status bits.
    for output in 0..OUTPUTS as u8 {
        nvic::unpend(output_line(output));
    }
    defmt::info!("HWCHK-IRQ scan end");
}

/// How many sensor sends [`after_ring`] samples.
const RING_SAMPLES: u32 = 5;

/// Step 5: called right after a sensor send rang MU7 side A. Logs every input
/// asserted in the next few status reads, before Linux's handler masks MU7_A.
pub fn after_ring(seq: u32) {
    if seq >= RING_SAMPLES {
        return;
    }
    let mut seen = [0u32; WORDS];
    for _ in 0..64 {
        for (word, bits) in status_words().iter().enumerate() {
            seen[word] |= bits;
        }
    }
    let mut set = 0;
    for (word, bits) in seen.iter().enumerate() {
        let mut bits = *bits;
        while bits != 0 {
            let input = (WORDS - 1 - word) * 32 + bits.trailing_zeros() as usize;
            bits &= bits - 1;
            set += 1;
            defmt::info!(
                "HWCHK-IRQ ring seq={=u32} asserted input={=usize} out={=usize}",
                seq,
                input,
                input / INPUTS_PER_OUTPUT
            );
        }
    }
    defmt::info!("HWCHK-IRQ ring seq={=u32} done asserted={=usize}", seq, set);
}
