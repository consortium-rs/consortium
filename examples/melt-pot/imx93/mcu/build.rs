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

    // `Consortium.dma.toml` declares `[peripheral.tpm1]`, so the module
    // `csti build` generates from it hands out `TPM1`; only that build runs the
    // SUP-A1 DMA check (`src/dma_check.rs`). Every other manifest leaves it out.
    println!("cargo:rustc-check-cfg=cfg(dma_check)");
    // `Consortium.platform.toml` declares `[peripheral.lpuart2]`; only that
    // build runs the SUP-C2.9 board run (`src/platform_check.rs`). Both builds
    // give the CM33 LPI2C2, so both run the SUP-A4 I2C check (`i2c_check`).
    println!("cargo:rustc-check-cfg=cfg(platform_check)");
    println!("cargo:rustc-check-cfg=cfg(i2c_check)");
    // `Consortium.runtime.toml` declares the `edge_sense` GPIO; only that build
    // runs the SUP-D runtime run (`src/runtime_check.rs`).
    println!("cargo:rustc-check-cfg=cfg(runtime_check)");
    println!("cargo:rustc-check-cfg=cfg(timer_check)");
    println!("cargo:rerun-if-env-changed=CONSORTIUM_SCATTER_CHECK");
    println!("cargo:rustc-check-cfg=cfg(scatter_imx9)");
    println!("cargo:rustc-check-cfg=cfg(scatter_stm32mp2)");
    println!("cargo:rustc-check-cfg=cfg(uart_check_imx9)");
    println!("cargo:rustc-check-cfg=cfg(uart_check_stm32mp2)");
    println!("cargo:rustc-check-cfg=cfg(uart_check)");
    println!("cargo:rerun-if-env-changed=CONSORTIUM_UART_CHECK");
    println!("cargo:rerun-if-env-changed=CONSORTIUM_CAN_CHECK");
    println!("cargo:rustc-check-cfg=cfg(can_check)");
    println!("cargo:rustc-check-cfg=cfg(can_check_imx9)");
    println!("cargo:rustc-check-cfg=cfg(can_check_stm32mp2)");
    // `time_driver = "systick"` (the runtime manifest) leaves LPIT1 unused, so
    // `HIL M2` grades the SysTick exception instead (`src/hil.rs`).
    println!("cargo:rustc-check-cfg=cfg(systick_time_driver)");
    println!("cargo:rerun-if-changed=src/consortium.gen.rs");
    let generated = std::fs::read_to_string("src/consortium.gen.rs").unwrap_or_default();
    if generated.contains("pub LPUART2_RTS_CTS:")
        && std::env::var_os("CONSORTIUM_UART_CHECK").is_some()
    {
        println!("cargo:rustc-cfg=uart_check");
        println!("cargo:rustc-cfg=uart_check_imx9");
    }
    if generated.contains("pub DMA3_CH23:")
        && std::env::var_os("CONSORTIUM_SCATTER_CHECK").is_some()
    {
        println!("cargo:rustc-cfg=scatter_imx9");
    }
    if generated.contains("pub TPM1:") {
        println!("cargo:rustc-cfg=dma_check");
    }
    if generated.contains("pub LPUART2:") && generated.contains("pub LPI2C2:") {
        println!("cargo:rustc-cfg=platform_check");
    }
    if generated.contains("pub LPI2C2:") {
        println!("cargo:rustc-cfg=i2c_check");
    }
    if generated.contains("pub EDGE_SENSE:") {
        println!("cargo:rustc-cfg=runtime_check");
    }
    if generated.contains("pub CAN1:") && std::env::var_os("CONSORTIUM_CAN_CHECK").is_some() {
        println!("cargo:rustc-cfg=can_check");
        println!("cargo:rustc-cfg=can_check_imx9");
    }
    if generated.contains("pub TIMER_PHASE_A:") {
        println!("cargo:rustc-cfg=timer_check");
    }
    if generated.contains("systick_time_driver!") {
        println!("cargo:rustc-cfg=systick_time_driver");
    }
}
