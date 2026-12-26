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

fn main() {
    // `csti build` generates this from the lowered remoteproc layout before
    // Cargo starts; changing the manifest must therefore relink the firmware.
    println!("cargo:rerun-if-changed=memory.x");

    // `Consortium.dma.toml` declares `[peripheral.lpuart3]`, so the module
    // `csti build` generates from it hands out `LPUART3`; only that build runs the
    // SUP-A1 DMA check (`src/dma_check.rs`) and the SUP-A3 IRQSTEER check
    // (`src/irq_check.rs`). Every other manifest leaves them out.
    //
    // `Consortium.platform.toml` (SUP-C3.6) also owns LPUART3, plus CAN1, which
    // no other manifest declares: that build runs `src/platform_check.rs`
    // instead. `Consortium.refusal.toml` adds LPI2C1 for its `HIL P5`.
    println!("cargo:rustc-check-cfg=cfg(dma_check)");
    println!("cargo:rustc-check-cfg=cfg(platform_check)");
    println!("cargo:rustc-check-cfg=cfg(refusal_check)");
    println!("cargo:rerun-if-changed=src/consortium.gen.rs");
    let generated = std::fs::read_to_string("src/consortium.gen.rs").unwrap_or_default();
    let platform = generated.contains("pub CAN1:");
    if platform {
        println!("cargo:rustc-cfg=platform_check");
        if generated.contains("pub LPI2C1:") {
            println!("cargo:rustc-cfg=refusal_check");
        }
    } else if generated.contains("pub LPUART3:") {
        println!("cargo:rustc-cfg=dma_check");
    }
}
