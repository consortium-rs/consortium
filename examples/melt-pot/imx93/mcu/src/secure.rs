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

//! i.MX 93 CM33 secure stage: a fixed assembly routine (`secure.s`) and the op
//! table it applies before handing over to this firmware in non-secure state.
//!
//! Prototype for roadmap SUP-C2. The table is hand-written for the bring-up
//! manifest (no `[peripheral.*]`, MU1 doorbell, LPIT1 time driver, IPC and
//! debug ring in OCRAM); `consortium-cfg` is meant to generate it later.
//!
//! Nothing here is called from Rust: the routine is the CM33's reset entry.
//! `.s0_vectors` opens the `.interrupts` output section, which NXP's `imx_rproc`
//! takes the boot address from, placed at the boot address by
//! `[remoteproc.cm33.regions]` in the manifest. The routine reaches the table by
//! symbol.
//!
//! TRDC is written through its secure alias (`0x5…`): the SAU's peripheral
//! region makes `0x4…` accesses non-secure once it is enabled, and TF-A lets
//! only secure privileged accesses reach TRDC's registers.
//!
//! TRDC block words are `TRDC + 0x1_0000 + 0x2000·mbc + 0x200·DID + mem + 4·(blk / 8)`,
//! four bits per block, `NSE` in bit `4·(blk % 8) + 3`; the CM33 is DID 2. Setting
//! `NSE` keeps each block's policy and refuses secure accesses to it from then on.

core::arch::global_asm!(include_str!("secure.s"), options(raw));

/// One read-modify-write: `*address = (*address & !clear_mask) | set_bits`.
type Op = [u32; 3];

/// Extra grants for the SUP-A1 DMA check (`Consortium.dma.toml`, see `build.rs`).
const DMA_CHECK_OPS: usize = if cfg!(dma_check) { 4 } else { 0 };

/// Ordered register writes the secure stage applies; ends at address 0.
#[unsafe(no_mangle)]
#[unsafe(link_section = ".s2_ops")]
#[used]
static S_OPS: [Op; 27 + DMA_CHECK_OPS] = [
    // --- TRDC_A (0x4427_0000, written at 0x5427_0000, AONMIX, never reinitialized by TF-A) ---
    // MBC1 mem0, code TCM, 32 x 4 KiB: blocks 2-31 (0x0FFE_2000..) to user code;
    // blocks 0-1 hold this stage and stay secure.
    [0x5428_2440, 0x8888_8800, 0x8888_8800],
    [0x5428_2444, 0x8888_8888, 0x8888_8888],
    [0x5428_2448, 0x8888_8888, 0x8888_8888],
    [0x5428_244C, 0x8888_8888, 0x8888_8888],
    // MBC1 mem1, system TCM, 32 x 4 KiB: blocks 1-31 (0x2000_1000..; RAM at
    // 0x2000_3000, resource table at 0x2001_E000) to user code.
    [0x5428_2580, 0x8888_8880, 0x8888_8880],
    [0x5428_2584, 0x8888_8888, 0x8888_8888],
    [0x5428_2588, 0x8888_8888, 0x8888_8888],
    [0x5428_258C, 0x8888_8888, 0x8888_8888],
    // MBC0 mem0, AIPS1, 128 x 64 KiB, block = (address - 0x4400_0000) / 0x1_0000.
    // block 35, MU1 side B (0x4423_0000): the CM33's window; side A (block 34) is Linux's.
    [0x5428_0450, 0x0000_8000, 0x0000_8000],
    [0x5428_0454, 0x8000_0000, 0x8000_0000], // block 47, LPIT1 (0x442F_0000)
    // Prototype shortcut: drivers still open their LPCG gates at runtime, so
    // user code gets the CCM. The generated stage opens the gates itself and
    // keeps CCM secure-only.
    [0x5428_0460, 0x0080_0000, 0x0080_0000], // block 69, CCM (0x4445_0000)
    // DMA build only: eDMA3 (0x4400_0000), TPM1 (0x4431_0000) and LPI2C2.
    #[cfg(dma_check)] // block 0, eDMA3 management page
    [0x5428_0440, 0x0000_0008, 0x0000_0008],
    #[cfg(dma_check)] // blocks 24-25, eDMA3 channel 23/24 TCDs (0x4418_0000, 0x4419_0000)
    [0x5428_044C, 0x0000_0088, 0x0000_0088],
    #[cfg(dma_check)] // block 49, TPM1
    [0x5428_0458, 0x0000_0080, 0x0000_0080],
    #[cfg(dma_check)] // block 53, LPI2C2 (0x4435_0000), for the SUP-A4 I2C check
    [0x5428_0458, 0x0080_0000, 0x0080_0000],
    // OCRAM (TRDC_N MBC3, word 0 of both mem0 and mem1, blocks 0-7 of 16 KiB:
    // the IPC window and the debug ring; the CM33's accesses are checked in mem1)
    // is granted by `secure.s` itself as its last step, so its breadcrumbs in the
    // debug ring's header can still be written until the handover.
    // --- SAU: non-secure regions (base | limit, ENABLE in RLAR bit 0) ---
    [0xE000_EDD8, 0xFFFF_FFFF, 0], // RNR 0: user code, code TCM
    [0xE000_EDDC, 0xFFFF_FFFF, 0x0FFE_2000],
    [0xE000_EDE0, 0xFFFF_FFFF, 0x0FFF_FFE1],
    [0xE000_EDD8, 0xFFFF_FFFF, 1], // RNR 1: user code, system TCM
    [0xE000_EDDC, 0xFFFF_FFFF, 0x2000_1000],
    [0xE000_EDE0, 0xFFFF_FFFF, 0x2001_FFE1],
    [0xE000_EDD8, 0xFFFF_FFFF, 2], // RNR 2: OCRAM, IPC and debug ring
    [0xE000_EDDC, 0xFFFF_FFFF, 0x2048_0000],
    [0xE000_EDE0, 0xFFFF_FFFF, 0x204B_FFE1],
    [0xE000_EDD8, 0xFFFF_FFFF, 3], // RNR 3: peripherals, the HAL's 0x4xxx addresses
    [0xE000_EDDC, 0xFFFF_FFFF, 0x4000_0000],
    [0xE000_EDE0, 0xFFFF_FFFF, 0x4FFF_FFE1],
    [0xE000_EDD0, 0x0000_0003, 0x0000_0001], // SAU_CTRL: ENABLE, ALLNS = 0
    // --- Core settings for user code ---
    [0xE000_ED8C, 0x0000_0C00, 0x0000_0C00], // NSACR: CP10/CP11 (FPU) to non-secure
    // AIRCR.BFHFNMINS is set by `secure.s` right before the handover: once set,
    // faults are taken non-secure, through `VTOR_NS`, which is only valid then.
    [0xE000_ED24, 0x0008_0000, 0x0008_0000], // SHCSR: SECUREFAULTENA
    [0, 0, 0],
];
