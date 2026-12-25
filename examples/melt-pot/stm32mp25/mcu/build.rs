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

    // `Consortium.dma.toml` declares `[peripheral.tim3]`, so the module
    // `csti build` generates from it hands out `TIM3`; only that build runs the
    // SUP-A1 DMA check (`src/dma_check.rs`). Every other manifest leaves it out.
    println!("cargo:rustc-check-cfg=cfg(dma_check)");
    // `Consortium.platform.toml` declares `[peripheral.usart6]` and
    // `[peripheral.i2c1]`; only that build runs the SUP-C1.8 board run
    // (`src/platform_check.rs`). `Consortium.rich.toml` has USART6 without
    // I2C1, so the pair is the switch. The DMA and platform builds both give
    // the CM33 I2C1, so both run the SUP-A4 I2C check (`i2c_check`).
    println!("cargo:rustc-check-cfg=cfg(platform_check)");
    println!("cargo:rustc-check-cfg=cfg(i2c_check)");
    println!("cargo:rustc-check-cfg=cfg(serial_bus_check)");
    println!("cargo:rerun-if-env-changed=CONSORTIUM_SERIAL_BUS_CHECK");
    // `Consortium.runtime.toml` declares the `edge_sense` GPIO; only that build
    // runs the SUP-D runtime run (`src/runtime_check.rs`).
    println!("cargo:rustc-check-cfg=cfg(runtime_check)");
    println!("cargo:rustc-check-cfg=cfg(timer_check)");
    println!("cargo:rerun-if-env-changed=CONSORTIUM_SCATTER_CHECK");
    println!("cargo:rustc-check-cfg=cfg(scatter_imx9)");
    println!("cargo:rustc-check-cfg=cfg(scatter_stm32mp2)");
    println!("cargo:rustc-check-cfg=cfg(uart_check_stm32mp2)");
    println!("cargo:rustc-check-cfg=cfg(uart_check_imx9)");
    println!("cargo:rustc-check-cfg=cfg(uart_check)");
    println!("cargo:rerun-if-env-changed=CONSORTIUM_UART_CHECK");
    println!("cargo:rerun-if-env-changed=CONSORTIUM_CAN_CHECK");
    println!("cargo:rustc-check-cfg=cfg(can_check)");
    println!("cargo:rustc-check-cfg=cfg(can_check_imx9)");
    println!("cargo:rustc-check-cfg=cfg(can_check_stm32mp2)");
    // `time_driver = "systick"` (the runtime manifest) leaves TIM2 unused, so
    // `HIL M2` grades the SysTick exception instead (`src/hil.rs`).
    println!("cargo:rustc-check-cfg=cfg(systick_time_driver)");
    println!("cargo:rerun-if-changed=src/consortium.gen.rs");
    let generated = std::fs::read_to_string("src/consortium.gen.rs").unwrap_or_default();
    if generated.contains("pub USART6_RTS_CTS:")
        && std::env::var_os("CONSORTIUM_UART_CHECK").is_some()
    {
        println!("cargo:rustc-cfg=uart_check");
        println!("cargo:rustc-cfg=uart_check_stm32mp2");
    }
    if generated.contains("pub LPDMA_Channel0:")
        && std::env::var_os("CONSORTIUM_SCATTER_CHECK").is_some()
    {
        println!("cargo:rustc-cfg=scatter_stm32mp2");
    }
    if generated.contains("pub TIM3:") {
        println!("cargo:rustc-cfg=dma_check");
    }
    if generated.contains("pub USART6:") && generated.contains("pub I2C1:") {
        println!("cargo:rustc-cfg=platform_check");
    }
    if generated.contains("pub I2C3:")
        && generated.contains("pub SPI1:")
        && generated.contains("pub HPDMA3_Channel1:")
        && std::env::var_os("CONSORTIUM_SERIAL_BUS_CHECK").is_some()
    {
        println!("cargo:rustc-cfg=serial_bus_check");
    } else if generated.contains("pub I2C1:") {
        println!("cargo:rustc-cfg=i2c_check");
    }
    if generated.contains("pub EDGE_SENSE:") {
        println!("cargo:rustc-cfg=runtime_check");
    }
    if generated.contains("pub FDCAN1:") && std::env::var_os("CONSORTIUM_CAN_CHECK").is_some() {
        println!("cargo:rustc-cfg=can_check");
        println!("cargo:rustc-cfg=can_check_stm32mp2");
    }
    if generated.contains("pub TIMER_PHASE_A:") {
        println!("cargo:rustc-cfg=timer_check");
    }
    if generated.contains("systick_time_driver!") {
        println!("cargo:rustc-cfg=systick_time_driver");
    }

    println!("cargo:rustc-link-arg-bins=--nmagic");
    println!("cargo:rustc-link-arg-bins=-Tlink.x");
    println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
}
