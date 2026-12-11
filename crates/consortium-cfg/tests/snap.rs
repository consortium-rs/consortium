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

//! Snapshot coverage for the `components` code generators. Generated token
//! streams are reparsed and pretty-printed so the snapshots stay readable and
//! the test fails if the emitted code stops being valid Rust.

use std::collections::HashMap;

use consortium_cfg::analysis::vector_table::{BellA, HardwareDoorbell};
use consortium_cfg::emit::rust::address::{Address, ApAddress};
use consortium_cfg::emit::rust::interrupt::InterruptLine;
use consortium_cfg::emit::rust::ipc::{
    Channel, DoorbellMeta, DoorbellRingerSide, DoorbellSource, ShmNode, Transceiver,
    initialize_instances,
};
use consortium_cfg::emit::rust::region::Region;
use consortium_cfg_common::config::{Codec, McoreName, VisibleCore};
use consortium_cfg_common::database::{HardwareDoorbellPeripheralType, MemoryRegionType};
use proc_macro2::TokenStream;
use quote::format_ident;

/// Pretty-print a fragment of statements by wrapping it in a function body, so
/// `prettyplease` can format it and we assert the output is valid Rust.
fn stmts(tokens: TokenStream) -> String {
    let wrapped: TokenStream = quote::quote! { fn _generated() { #tokens } };
    consortium_cfg::render(wrapped).expect("generated code should parse as Rust")
}

/// Pretty-print a fragment that is a single expression.
fn expr(tokens: TokenStream) -> String {
    let wrapped: TokenStream = quote::quote! { fn _generated() { let _ = #tokens; } };
    consortium_cfg::render(wrapped).expect("generated code should parse as Rust")
}

/// Pretty-print a fragment that is a sequence of items (e.g. struct + impl).
fn items(tokens: TokenStream) -> String {
    consortium_cfg::render(tokens).expect("generated code should parse as Rust")
}

fn cm33() -> VisibleCore {
    VisibleCore::Mcore(McoreName::Cm33)
}

fn cm7() -> VisibleCore {
    VisibleCore::Mcore(McoreName::Cm7)
}

/// An address mapped both through an AP UIO window and a controller-core
/// physical pointer, so both `memory_lookup` arms can be exercised.
fn shared_address(mmap_id: usize, cp_addr: u32) -> Address {
    Address {
        ap: ApAddress { uio_id: 0, mmap_id },
        cp: HashMap::from([(cm33(), cp_addr)]),
    }
}

fn transceiver() -> Transceiver {
    Transceiver {
        name: "ping".to_string(),
        doorbell_address: shared_address(2, 0x4400_0000),
        mtu: 256,
        codec: Codec::Postcard,
        region: Region {
            r#type: MemoryRegionType::Sram,
            cache: false,
            address: shared_address(1, 0x3400_0000),
            length: 0x8000,
        },
        channel_primary: (
            VisibleCore::Ap,
            Channel {
                doorbell_chan: 0,
                ack_chan: None,
                type_name: "Ping".to_string(),
                buffer_name: "ping_tx_buf".to_string(),
            },
        ),
        channel_secondary: (
            cm33(),
            Channel {
                doorbell_chan: 1,
                ack_chan: None,
                type_name: "Pong".to_string(),
                buffer_name: "ping_rx_buf".to_string(),
            },
        ),
        doorbell: DoorbellMeta {
            r#type: HardwareDoorbellPeripheralType::Ipcc,
            id: Some(1),
        },
        doorbell_window: (DoorbellRingerSide::Primary, DoorbellRingerSide::Secondary),
    }
}

#[test]
fn transceiver_primary_side_binds_uio_notifier() {
    let uio = format_ident!("uio");
    // The build phase resolves the AP region/doorbell and binds the UIO notifier;
    // it evaluates to the unsplit transport (handshake deferred to `connect`).
    let tokens = transceiver().build_field_init(
        VisibleCore::Ap,
        &uio,
        DoorbellSource::Uio,
        "::consortium_hal_stm32mp2",
    );
    insta::assert_snapshot!(expr(tokens));
}

#[test]
fn transceiver_secondary_side_uses_controller_addresses() {
    let uio = format_ident!("uio");
    // A controller core takes the doorbell's peripheral singleton rather than a
    // mapped base; `__db_ipcc1` is the parameter the endpoint installer binds.
    let tokens = transceiver().build_field_init(
        cm33(),
        &uio,
        DoorbellSource::Owned(format_ident!("__db_ipcc1")),
        "::consortium_hal_stm32mp2",
    );
    insta::assert_snapshot!(expr(tokens));
}

#[test]
fn region_initialize_uncached_ap() {
    let uio = format_ident!("uio");
    let tokens = transceiver().region.initialize(VisibleCore::Ap, &uio);
    insta::assert_snapshot!(expr(tokens));
}

#[test]
fn bella_nvic_enable_for_controller_core() {
    let mut bella = BellA {
        bells: vec![
            HardwareDoorbell {
                name: "ipcc1".to_string(),
                address: shared_address(0, 0),
                r#type: HardwareDoorbellPeripheralType::Ipcc,
                id: Some(1),
                channels: vec![0],
                irq: HashMap::from([(cm33(), InterruptLine::new(171))]),
                side: HashMap::from([(cm33(), DoorbellRingerSide::Secondary)]),
            },
            HardwareDoorbell {
                name: "ipcc2".to_string(),
                address: shared_address(0, 0),
                r#type: HardwareDoorbellPeripheralType::Ipcc,
                id: Some(2),
                channels: vec![1],
                irq: HashMap::from([(cm33(), InterruptLine::new(175))]),
                side: HashMap::from([(cm33(), DoorbellRingerSide::Secondary)]),
            },
        ],
    };
    // Same resolution the lowering performs, against the bundled cm33 map —
    // the core whose interrupt table the STM32MP2 PAC ships.
    let map = consortium_cfg::chipmap::load("stm32mp257fai3", "cm33").expect("bundled cm33 map");
    assert!(map.has_pac_interrupts());
    bella.resolve_variants(|_, number| map.irq_by_number(number).map(|irq| irq.name.clone()));

    let tokens = bella
        .nvic_enable(&cm33(), "::consortium_hal_stm32mp2")
        .expect("controller core has irqs");
    insta::assert_snapshot!(stmts(tokens));
}

/// A second transceiver on a distinct doorbell, core, and codec, so a
/// multi-endpoint `ShmNode` exercises more than one of every generated arm.
fn pong() -> Transceiver {
    Transceiver {
        name: "pong".to_string(),
        doorbell_address: Address {
            ap: ApAddress {
                uio_id: 2,
                mmap_id: 0,
            },
            cp: HashMap::from([(cm7(), 0x4500_0000)]),
        },
        mtu: 512,
        codec: Codec::Rkyv,
        region: Region {
            r#type: MemoryRegionType::Sram,
            cache: false,
            address: Address {
                ap: ApAddress {
                    uio_id: 0,
                    mmap_id: 1,
                },
                cp: HashMap::from([(cm7(), 0x3404_0000)]),
            },
            length: 0x4000,
        },
        channel_primary: (
            VisibleCore::Ap,
            Channel {
                doorbell_chan: 2,
                ack_chan: None,
                type_name: "Telemetry".to_string(),
                buffer_name: "pong_tx_buf".to_string(),
            },
        ),
        channel_secondary: (
            cm7(),
            Channel {
                doorbell_chan: 3,
                ack_chan: None,
                type_name: "Command".to_string(),
                buffer_name: "pong_rx_buf".to_string(),
            },
        ),
        doorbell: DoorbellMeta {
            r#type: HardwareDoorbellPeripheralType::Ipcc,
            id: Some(2),
        },
        doorbell_window: (DoorbellRingerSide::Primary, DoorbellRingerSide::Secondary),
    }
}

/// A multi-transceiver node spanning two doorbell families, two codecs, and two
/// controller cores. The full channel definitions + endpoint installers are the
/// most representative "complicated IR -> code" surface.
fn shm_node() -> ShmNode {
    ShmNode::new(vec![transceiver(), pong()])
}

#[test]
fn shm_node_ap_side_emits_full_endpoint_struct() {
    let uio = format_ident!("uio");
    let ty_crate: syn::Path = syn::parse_str("::shared").unwrap();
    let tokens = initialize_instances(
        &shm_node(),
        VisibleCore::Ap,
        &uio,
        &ty_crate,
        "::consortium_hal_stm32mp2",
        &[],
    );
    insta::assert_snapshot!(items(tokens));
}

#[test]
fn shm_node_controller_side_emits_single_endpoint_struct() {
    // A controller core only participates in the transceivers it is a party to,
    // but `ShmNode::initialize` still emits the whole node; the snapshot shows the
    // cm33 view (it is only a party to `ping`, so `pong`'s cm7 addresses are not
    // resolvable for this core).
    let uio = format_ident!("uio");
    let ty_crate: syn::Path = syn::parse_str("::shared").unwrap();
    let tokens = initialize_instances(
        &ShmNode::new(vec![transceiver()]),
        cm33(),
        &uio,
        &ty_crate,
        "::consortium_hal_stm32mp2",
        // The cm33 chip map reaches IPCC1, so its doorbell takes the singleton.
        &["IPCC1".to_string()],
    );
    insta::assert_snapshot!(items(tokens));
}

#[test]
fn controller_pins_require_the_imx95_family_scmi_backend() {
    use std::path::Path;

    for (fixture, driver, pins, gpio) in [
        (
            include_str!("configs/imx95/Consortium.toml"),
            "[peripheral.lpi2c1]",
            "pin.scl = \"I2C1_SCL\"",
            "GPIO_IO00",
        ),
        (
            include_str!("configs/imx952/Consortium.toml"),
            "[peripheral.lpuart3]",
            "pin.tx = \"GPIO_IO14\"",
            "GPIO_IO00",
        ),
    ] {
        let driver_pin = fixture.replacen(driver, &format!("{driver}\n{pins}"), 1);
        let gpio_pin =
            format!("{fixture}\n[gpio]\n{gpio} = {{ owner = \"cm7\", mode = \"output\" }}");
        for (source, site) in [(driver_pin, ".pin."), (gpio_pin, "gpio.GPIO_IO00")] {
            let frozen =
                consortium_cfg::compile_with_diagnostics(&source, Path::new("Consortium.toml"))
                    .unwrap_or_else(|error| panic!("{error}"));
            let error = frozen
                .analyses()
                .expect_err("the controller cannot apply these routes");
            let message = error.to_string();
            assert!(message.contains(site), "{message}");
            assert!(
                message.contains("requires the SCMI pin-control backend"),
                "{message}"
            );
        }
    }
}
