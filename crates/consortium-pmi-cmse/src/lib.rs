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

//! Secure reset stage for the i.MX 93 Cortex-M33.

#![no_std]

#[doc(hidden)]
pub mod __stage;
mod reset;

/// Emit the secure stage and its grant table for one i.MX 93 CM33 firmware.
///
/// ```no_run
/// consortium_pmi_cmse::stage! {
///     breadcrumbs: 0x2048_4000, // Optional debug ring base in the OCRAM NS alias.
///     reset: [
///         policy: [[0x5428_0024, 0xffff_ffff, 0x44]], // Read-only GLBAC1.
///         grants: [
///             [0x5428_0460, 0x00f0_0000, 0x0090_0000], // CCM.
///             // Code and system TCM grants follow.
///         ],
///         sau: [/* regions, including NSC, then SAU_CTRL */],
///         core: [/* NSACR, SHCSR and NVIC_ITNS */],
///         ocram: [[0x5902_6580, 0x8888_8888, 0x8888_8888]],
///     ],
///     clocks: [{ lpcg: 0x8a00, grant: [0x5428_0454, 0x8000_0000, 0x8000_0000] }],
///     pads: [{ pad: 0x10, mux: 0x10, daisy: 0, ctl: 0x021e,
///              ctl_offset: 0x1c0, ctl_mask: 0x67e, gpio: [0x5381_0010, 1, 0] }],
/// }
/// ```
///
/// Each operation is `[addr, clear, set]` and writes `(old & !clear) | set`.
/// Only `grants`, `ocram`, and clock `grant` entries are replayed with `set = 0`
/// at reset, before the stage reads the non-secure vectors. Keep only DID 2
/// TRDC block words in these lists, using their secure addresses. The clear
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
#[macro_export]
macro_rules! stage {
    (
        $(breadcrumbs: $breadcrumbs:expr,)?
        reset: [
            policy: [$($policy:expr),* $(,)?],
            grants: [$($grant:expr),* $(,)?],
            sau: [$($sau:expr),* $(,)?],
            core: [$($core:expr),* $(,)?],
            ocram: [$($ocram:expr),* $(,)?] $(,)?
        ],
        clocks: [$({ lpcg: $lpcg:expr, grant: $clock_grant:expr }),* $(,)?],
        pads: [$({ pad: $pad:expr, mux: $mux:expr, daisy: $daisy:expr, ctl: $ctl:expr
                  $(, ctl_offset: $ctl_offset:expr, ctl_mask: $ctl_mask:expr, gpio: $gpio:expr)?
                }),* $(,)?]
        $(,)?
    ) => {
        const _: () = {
            use $crate::__stage::{Clock, Op, Pad, Table, revoke_ops};

            const POLICY: &[Op] = &[$($policy),*];
            const GRANTS: &[Op] = &[$($grant),*];
            const SAU: &[Op] = &[$($sau),*];
            const CORE: &[Op] = &[$($core),*];
            const OCRAM: &[Op] = &[$($ocram),*];
            const CLOCKS: &[Clock] = &[$(Clock { lpcg: $lpcg, grant: $clock_grant }),*];
            const PADS: &[Pad] = &[$(
                $crate::stage!(@pad $pad, $mux, $daisy, $ctl $(, $ctl_offset, $ctl_mask, $gpio)?)
            ),*];

            #[unsafe(no_mangle)]
            #[unsafe(link_section = ".s2_ops")]
            #[used]
            static __s_revoke: Table<Op, { GRANTS.len() + CLOCKS.len() + OCRAM.len() }> =
                revoke_ops(GRANTS, CLOCKS, OCRAM);

            $crate::stage!(@table __s_policy, Op, POLICY);
            $crate::stage!(@table __s_grants, Op, GRANTS);
            $crate::stage!(@table __s_sau, Op, SAU);
            $crate::stage!(@table __s_core, Op, CORE);
            $crate::stage!(@table __s_ocram, Op, OCRAM);
            $crate::stage!(@table __s_clocks, Clock, CLOCKS);
            $crate::stage!(@table __s_pads, Pad, PADS);
        };

        $crate::__stage_reset!($crate::stage!(@breadcrumbs $($breadcrumbs)?));
    };
    (@pad $pad:expr, $mux:expr, $daisy:expr, $ctl:expr) => {
        $crate::stage!(@pad $pad, $mux, $daisy, $ctl, 0, 0, [0; 3])
    };
    (@pad $pad:expr, $mux:expr, $daisy:expr, $ctl:expr, $offset:expr, $mask:expr, $gpio:expr) => {
        $crate::__stage::Pad {
            pad: $pad, mux: $mux, daisy: $daisy, ctl: $ctl,
            ctl_offset: $offset, ctl_mask: $mask, gpio: $gpio,
        }
    };
    (@breadcrumbs) => { 0 };
    (@breadcrumbs $addr:expr) => { $addr };
    (@table $name:ident, $entry:ty, $entries:ident) => {
        #[unsafe(no_mangle)]
        #[unsafe(link_section = ".s2_ops")]
        #[used]
        static $name: Table<$entry, { $entries.len() }> = Table::from_slice($entries);
    };
}
