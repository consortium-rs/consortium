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

//! Secure startup and clock and pad services for the i.MX 93 Cortex-M33.
//!
//! [`stage!`] emits the reset routine and CMSE entry points. Invoke it once
//! with the board's reset operations and grants. Follow the macro's memory
//! layout and linker requirements.
//!
//! The `mimx93` feature adds the non-secure `Cmse` claim backend. [`facts`]
//! provides table definitions and version information for host tools.
//!
//! [Consortium guide](https://book.csti.dev/content/guide/runtime.html)

#![no_std]

#[doc(hidden)]
pub mod __stage;
#[cfg(feature = "mimx93")]
mod cmse;
pub mod facts;
mod reset;
mod services;

#[cfg(feature = "mimx93")]
pub use cmse::{Cmse, Error, Version, encode_pad};

/// Emit the secure stage and its grant table for one i.MX 93 CM33 firmware.
///
/// ```no_run
/// consortium_pmi_cmse::stage! {
///     breadcrumbs: 0x2048_4000, // Optional debug ring base in the OCRAM NS alias.
///     reset: [
///         // GLBAC1: secure read/write, non-secure read-only.
///         policy: [[0x5428_0024, 0xffff_ffff, 0x6644]],
///         // Linux (domain 3) loses the stage's RAM.
///         close: [[0x5428_2780, 0x0000_0008, 0]],
///         grants: [
///             [0x5428_0460, 0x00f0_0000, 0x0090_0000], // CCM.
///             // Code and system TCM grants follow.
///         ],
///         sau: [/* regions, including NSC, then SAU_CTRL */],
///         core: [/* NSACR, SHCSR and NVIC_ITNS */],
///         ocram: [[0x5902_6580, 0x8888_8888, 0x8888_8888]],
///     ],
///     clocks: [{ lpcg: 0x8f40, root: 0x1100, grant: [0x5428_0458, 0x0008_0000, 0x0008_0000] }],
///     pads: [{ pad: 0x10, mux: 0x10, daisy: 0, ctl: 0x021e,
///              ctl_offset: 0x1c0, ctl_mask: 0x67e, gpio: [0x5381_0010, 1, 0] }],
/// }
/// ```
///
/// Each operation is `[addr, clear, set]` and writes `(old & !clear) | set`.
/// The first `grants` entry is CCM's read-only grant. The clock services return
/// that block to its boot state (secure, GLBAC0) while they write an LPCG,
/// because a block granted to non-secure code refuses secure accesses.
/// Clock `grant` entries set NSE bits only, with `clear == set`. Their rows of
/// one LPCG key must be adjacent and name the same `root`. A clock's optional
/// `root` is the CCM-relative offset of the functional root feeding its gate
/// (`CLOCK_ROOTn_CONTROL`). The gate's first claim clears that root's `OFF`
/// bit before it opens the LPCG, and no release sets it again (Linux may hold
/// the same root by then).
/// `close` takes memory away from Linux and other bus masters. The stage applies it
/// at reset before it handles any data, and nothing opens it again until the SoC
/// resets. Its entries only clear bits. When they cover the stage's RAM, Linux must
/// never write there again, so the firmware image must not load anything into it.
/// A secure fault is recorded outside that RAM, at [`facts::FAULT_RECORD`].
/// Only `grants`, `ocram`, and clock `grant` entries are replayed with `set = 0`
/// at reset, before the stage reads the non-secure vectors. Keep only DID 2
/// TRDC block words and region descriptors in these lists, using their secure
/// addresses. Revoking a region descriptor clears its valid bit, so the firmware
/// has no DDR access until the grants are applied again. The clear
/// masks must cover every NSE bit the firmware can set and must leave blocks
/// outside its grants intact. Keep the stage's code and stack blocks secure.
/// The optional debug ring must be covered by the OCRAM grants.
/// Multiple clock rows may have the same LPCG key when one gate controls
/// registers in multiple TRDC words. An enable or disable applies all its rows.
///
/// The linker script must place and keep `.s0_vectors`, `.s1_text`, and
/// `.s2_ops`, in that order, in the `.interrupts` output section at the boot
/// address. It must define `__s_stack_top` and `__s_stack_base` for the secure
/// stack and `__vector_table` at the non-secure vector origin. The stack must
/// be eight-byte aligned and accessible in secure state throughout reset.
/// It must also place `.s3_state` (the services' counts, zeroed at reset)
/// between `__s_state_start` and `__s_state_end` in secure RAM, and `.nsc`
/// (the four 8-byte entry veneers) in the SAU's NSC region.
///
/// A pad claim's arguments are the pad's mux-register offset, its mux word, its
/// daisy word, and `ctl_mask << 16 | ctl`. They must match an entry exactly.
#[macro_export]
macro_rules! stage {
    (
        $(breadcrumbs: $breadcrumbs:expr,)?
        reset: [
            policy: [$($policy:expr),* $(,)?],
            close: [$($close:expr),* $(,)?],
            grants: [$($grant:expr),* $(,)?],
            sau: [$($sau:expr),* $(,)?],
            core: [$($core:expr),* $(,)?],
            ocram: [$($ocram:expr),* $(,)?] $(,)?
        ],
        clocks: [$({ lpcg: $lpcg:expr $(, root: $root:expr)?, grant: $clock_grant:expr }),* $(,)?],
        pads: [$({ pad: $pad:expr, mux: $mux:expr, daisy: $daisy:expr, ctl: $ctl:expr
                  $(, ctl_offset: $ctl_offset:expr, ctl_mask: $ctl_mask:expr, gpio: $gpio:expr $(, gpio_trdc: $gpio_trdc:expr $(, icns: $icns:expr)? )? )?
                }),* $(,)?]
        $(,)?
    ) => {
        const _: () = {
            use $crate::__stage::{
                Clock, Gate, Op, Pad, Row, State, Table, ccm, clears_only, gate_count, gates,
                revoke_ops, roots, rows, version, word_count,
            };

            const BREADCRUMBS: u32 = $crate::stage!(@breadcrumbs $($breadcrumbs)?);
            const POLICY: &[Op] = &[$($policy),*];
            const CLOSE: &[Op] = &[$($close),*];
            const _: () = assert!(clears_only(CLOSE), "`close` may only clear bits");
            const GRANTS: &[Op] = &[$($grant),*];
            const SAU: &[Op] = &[$($sau),*];
            const CORE: &[Op] = &[$($core),*];
            const OCRAM: &[Op] = &[$($ocram),*];
            const CLOCKS: &[Clock] = &[$(Clock {
                lpcg: $lpcg,
                root: $crate::stage!(@root $($root)?),
                grant: $clock_grant,
            }),*];
            const PADS: &[Pad] = &[$(
                $crate::stage!(@pad $pad, $mux, $daisy, $ctl $(, $ctl_offset, $ctl_mask, $gpio $(, $gpio_trdc $(, $icns)? )? )?)
            ),*];

            #[unsafe(no_mangle)]
            #[unsafe(link_section = ".s2_ops")]
            #[used]
            static __s_revoke: Table<Op, { GRANTS.len() + CLOCKS.len() + OCRAM.len() }> =
                revoke_ops(GRANTS, CLOCKS, OCRAM);

            $crate::stage!(@table __s_policy, Op, POLICY);
            $crate::stage!(@table __s_close, Op, CLOSE);
            $crate::stage!(@table __s_grants, Op, GRANTS);
            $crate::stage!(@table __s_sau, Op, SAU);
            $crate::stage!(@table __s_core, Op, CORE);
            $crate::stage!(@table __s_ocram, Op, OCRAM);
            $crate::stage!(@table __s_clocks, Clock, CLOCKS);
            $crate::stage!(@table __s_pads, Pad, PADS);

            const GATES: usize = gate_count(CLOCKS);
            const WORDS: usize = word_count(CLOCKS);

            #[unsafe(no_mangle)]
            #[unsafe(link_section = ".s2_ops")]
            #[used]
            static __s_gates: Table<Gate, GATES> = gates(CLOCKS);

            #[unsafe(no_mangle)]
            #[unsafe(link_section = ".s2_ops")]
            #[used]
            static __s_roots: Table<u32, GATES> = roots(CLOCKS);

            #[unsafe(no_mangle)]
            #[unsafe(link_section = ".s2_ops")]
            #[used]
            static __s_rows: Table<Row, { CLOCKS.len() }> = rows(CLOCKS);

            #[unsafe(no_mangle)]
            #[unsafe(link_section = ".s2_ops")]
            #[used]
            static __s_ccm: Op = ccm(GRANTS, CLOCKS);

            #[unsafe(no_mangle)]
            #[unsafe(link_section = ".s2_ops")]
            #[used]
            static __s_version: u32 =
                version(BREADCRUMBS, POLICY, CLOSE, GRANTS, SAU, CORE, OCRAM, CLOCKS, PADS);

            // Per gate: count in bits 7:0, the gate bits found in 15:8.
            #[unsafe(no_mangle)]
            #[unsafe(link_section = ".s3_state")]
            #[used]
            static __s_gate_state: State<GATES> = State::new();

            // One byte per block of each TRDC word the clock rows touch.
            #[unsafe(no_mangle)]
            #[unsafe(link_section = ".s3_state")]
            #[used]
            static __s_block_counts: State<{ 2 * WORDS }> = State::new();
        };

        $crate::__stage_reset!($crate::stage!(@breadcrumbs $($breadcrumbs)?));
        $crate::__stage_services!();
    };
    (@pad $pad:expr, $mux:expr, $daisy:expr, $ctl:expr) => {
        $crate::stage!(@pad $pad, $mux, $daisy, $ctl, 0, 0, [0; 3])
    };
    (@pad $pad:expr, $mux:expr, $daisy:expr, $ctl:expr, $offset:expr, $mask:expr, $gpio:expr) => {
        $crate::stage!(@pad $pad, $mux, $daisy, $ctl, $offset, $mask, $gpio, [0; 2])
    };
    (@pad $pad:expr, $mux:expr, $daisy:expr, $ctl:expr, $offset:expr, $mask:expr,
        $gpio:expr, $gpio_trdc:expr) => {
        $crate::stage!(@pad $pad, $mux, $daisy, $ctl, $offset, $mask, $gpio, $gpio_trdc, 0)
    };
    (@pad $pad:expr, $mux:expr, $daisy:expr, $ctl:expr, $offset:expr, $mask:expr,
        $gpio:expr, $gpio_trdc:expr, $icns:expr) => {
        $crate::__stage::Pad {
            pad: $pad, mux: $mux, daisy: $daisy, ctl: $ctl,
            ctl_offset: $offset, ctl_mask: $mask, gpio: $gpio, gpio_trdc: $gpio_trdc,
            icns: $icns,
        }
    };
    (@root) => { $crate::__stage::NO_ROOT };
    (@root $root:expr) => { $root };
    (@breadcrumbs) => { 0 };
    (@breadcrumbs $addr:expr) => { $addr };
    (@table $name:ident, $entry:ty, $entries:ident) => {
        #[unsafe(no_mangle)]
        #[unsafe(link_section = ".s2_ops")]
        #[used]
        static $name: Table<$entry, { $entries.len() }> = Table::from_slice($entries);
    };
}
