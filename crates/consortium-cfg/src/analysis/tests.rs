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

use super::*;
use crate::resolve::refuse_steered_doorbell;
use crate::{compile_with_diagnostics, emit::rust};
use consortium_data::config::{Codec, McoreName};
use consortium_data::database::VectorPlacement;
use std::path::Path;

const STM32: &str = include_str!("../../Consortium.example.stm32mp257.toml");

fn cm33() -> VisibleCore {
    VisibleCore::Mcore(McoreName::Cm33)
}

fn cm0p() -> VisibleCore {
    VisibleCore::Mcore(McoreName::Cm0p)
}

fn cm7() -> VisibleCore {
    VisibleCore::Mcore(McoreName::Cm7)
}

/// An i.MX 95 Linux + CM7 pair whose channel and debug ring sit in the DDR
/// window the System Manager grants both.
const IMX95_DDR: &str = r#"
    [profile]
    chip = "mimx9596xvt"
    shared = "./shared"
    deploy_root = "/opt/consortium"

    [endpoints]
    linux = "./app"
    cm7   = "./firmware"

    [dbg.cm7]
    memory = { base = 0x88300000, length = 0x2000 }
    mtu    = 64

    [[ipc.channel]]
    name          = "sensor"
    doorbell      = "mu7"
    pattern       = "memory"
    primary       = "linux"
    secondary     = "cm7"
    party.linux   = { chan = 6, type = "SensorData" }
    party.cm7     = { chan = 7, type = "MotionControl" }
    config.memory = { base = 0x88304000, length = 0x4000 }
    mtu           = 128
"#;

fn lowered() -> Analyses {
    analyze(STM32)
}

fn transceiver<'a>(ir: &'a Analyses, name: &str) -> &'a Transceiver {
    ir.cores
        .ipc
        .transceivers()
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("transceiver '{name}' present"))
}

#[test]
fn orders_uio_devices_by_ascending_memory_base() {
    let ir = lowered();
    let names: Vec<_> = ir
        .linux
        .uio
        .devices
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    // Every device is ordered by its mapped base: the SRAM carveouts
    // (dbg-shm @0x2006_2000, ipc-shm @0x2006_4000) precede the peripheral
    // doorbells (ipcc1 @0x4049_0000, ipcc2 @0x4625_0000).
    assert_eq!(names, ["dbg-shm", "ipc-shm", "ipcc1", "ipcc2"]);
}

#[test]
fn region_addresses_index_uio0_in_declaration_order() {
    let ir = lowered();
    let sensor = transceiver(&ir, "sensor");
    let lp = transceiver(&ir, "lp");

    // Both IPC regions share the ipc-shm device (uio1, after dbg-shm at
    // uio0); mmap slot follows declaration order.
    assert_eq!(
        sensor.region.address.ap,
        ApAddress {
            uio_id: 1,
            mmap_id: 0
        }
    );
    assert_eq!(
        lp.region.address.ap,
        ApAddress {
            uio_id: 1,
            mmap_id: 1
        }
    );

    // The controller side resolves to the manifest base plus the non-secure
    // SRAM alias (cm33 and cm0p are both non-secure here). Sensor lives in
    // SRAM2 (0x0006_4000), lp in LPSRAM3 (0x000C_4000).
    assert_eq!(sensor.region.address.cp[&cm33()], 0x2006_4000);
    assert_eq!(lp.region.address.cp[&cm0p()], 0x200C_4000);
}

#[test]
fn uio_windows_apply_non_secure_aliases() {
    let ir = lowered();

    // SRAM regions map through the non-secure memory alias (0x2000_0000),
    // so sensor at canonical 0x0006_4000 is exposed at 0x2006_4000.
    let (_, shm) = ir
        .linux
        .uio
        .devices
        .iter()
        .find(|(name, _)| name == "ipc-shm")
        .expect("shared-memory uio device");
    assert_eq!(shm.mmap[0].0, 0x2006_4000);

    // The IPCC1 doorbell window maps through the non-secure peripheral alias
    // (0x4000_0000): canonical 0x0049_0000 becomes 0x4049_0000.
    let (_, ipcc1) = ir
        .linux
        .uio
        .devices
        .iter()
        .find(|(name, _)| name == "ipcc1")
        .expect("ipcc1 uio device");
    assert_eq!(ipcc1.mmap[0].0, 0x4049_0000);
}

#[test]
fn controller_doorbell_base_applies_security_alias() {
    let ir = lowered();
    let sensor = transceiver(&ir, "sensor");
    // cm33 is non-secure, so it sees IPCC1 through the 0x4000_0000 alias.
    assert_eq!(sensor.doorbell_address.cp[&cm33()], 0x4049_0000);
}

#[test]
fn doorbell_addresses_get_their_own_uio_devices() {
    let ir = lowered();
    let sensor = transceiver(&ir, "sensor");
    let lp = transceiver(&ir, "lp");

    // Doorbells sort after both SRAM carveouts, so hsem is uio2 and ipcc2
    // is uio3 (ipc-shm @uio0, dbg-shm @uio1).
    assert_eq!(
        sensor.doorbell_address.ap,
        ApAddress {
            uio_id: 2,
            mmap_id: 0
        }
    );
    assert_eq!(
        lp.doorbell_address.ap,
        ApAddress {
            uio_id: 3,
            mmap_id: 0
        }
    );
}

#[test]
fn uses_explicit_primary_secondary_parties() {
    let ir = lowered();
    let sensor = transceiver(&ir, "sensor");

    // `primary = "linux"`, `secondary = "cm33"`.
    assert_eq!(sensor.channel_primary.0, VisibleCore::Ap);
    assert_eq!(sensor.channel_primary.1.doorbell_chan, 0);
    assert_eq!(sensor.channel_primary.1.type_name, "SensorData");
    assert_eq!(sensor.channel_secondary.0, cm33());
    assert_eq!(sensor.channel_secondary.1.doorbell_chan, 1);
    assert_eq!(sensor.channel_secondary.1.type_name, "MotionControl");
}

#[test]
fn carries_mtu_and_codec_through() {
    let ir = lowered();
    assert_eq!(transceiver(&ir, "sensor").mtu, 128);
    assert_eq!(transceiver(&ir, "sensor").codec, Codec::Postcard);
    assert_eq!(transceiver(&ir, "lp").codec, Codec::Rkyv);
}

/// On i.MX 93 Linux drives MU side A and the CM33 side B. The CM33's chip
/// map exposes both `MU1_MUA` and `MU1_MUB`, so the window must come from the
/// database rather than from whichever singleton the dump lists first:
/// choosing `MU1_MUA` would make the HAL constructor use the MUA window and
/// leaves both cores on the same half of the block.
#[test]
fn imx93_doorbell_puts_the_cm33_on_mub() {
    let manifest = r#"
        [profile]
        chip = "mimx9352"
        shared = "./shared"
        deploy_root = "/opt/consortium"

        [endpoints]
        linux = "./app"
        cm33  = "./firmware"

        [[ipc.channel]]
        name          = "sensor"
        doorbell      = "mu1"
        pattern       = "memory"
        primary       = "linux"
        secondary     = "cm33"
        party.linux   = { chan = 0, type = "SensorData" }
        party.cm33    = { chan = 1, type = "MotionControl" }
        config.memory = { base = 0x00480000, length = 0x4000 }
        mtu           = 128
    "#;
    let ir = analyze(manifest);
    let sensor = transceiver(&ir, "sensor");

    // Roles follow the manifest...
    assert_eq!(sensor.channel_primary.0, VisibleCore::Ap);
    assert_eq!(sensor.channel_secondary.0, cm33());
    // ...and so do the windows: Linux on MUA, the CM33 on MUB.
    assert_eq!(
        sensor.doorbell_window,
        (DoorbellRingerSide::Primary, DoorbellRingerSide::Secondary)
    );
    // The CM33 is on side B, one window above the block base (0x0423_0000
    // through the 0x4000_0000 non-secure alias) — `MU1_MUB` in its chip
    // dump. Linux takes MUA at the block base.
    assert_eq!(sensor.doorbell_address.cp[&cm33()], 0x4423_0000);
}

/// The i.MX 95 CM7 likewise reaches MU7 through MUB — the window offset
/// must apply to it, or it is handed Linux's half of the block.
#[test]
fn imx95_controller_doorbell_base_is_its_own_window() {
    let ir = analyze(IMX95_DDR);
    let sensor = transceiver(&ir, "sensor");
    assert_eq!(
        sensor.doorbell_window,
        (DoorbellRingerSide::Primary, DoorbellRingerSide::Secondary)
    );
    assert_eq!(sensor.doorbell_address.cp[&cm7()], 0x4244_0000);
}

/// i.MX 95 shares DDR, which every core addresses physically: neither the
/// CM7's embedded base, the debug ring, nor Linux's UIO windows may take the
/// SRAM alias (`0x2000_0000`), or both sides land 512 MiB off the window.
#[test]
fn dram_windows_take_no_memory_alias() {
    let ir = analyze(IMX95_DDR);
    let sensor = transceiver(&ir, "sensor");
    assert_eq!(sensor.region.r#type, MemoryRegionType::Dram);
    assert_eq!(sensor.region.address.cp[&cm7()], 0x8830_4000);

    let mmap = |device: &str| {
        ir.linux
            .uio
            .devices
            .iter()
            .find(|(name, _)| name == device)
            .unwrap_or_else(|| panic!("{device} uio device"))
            .1
            .mmap
            .clone()
    };
    assert_eq!(mmap("ipc-shm"), vec![(0x8830_4000, 0x4000)]);
    assert_eq!(mmap("dbg-shm"), vec![(0x8830_0000, 0x2000)]);
}

/// The generated vector must name the same window it forwards.
///
/// The vector's name comes from the chip map (looked up by the party's NVIC
/// number) while the side marker comes from the party's declared window, so
/// an `MU1_A` handler forwarding `Secondary` would mask the *other* half of
/// the block and starve the executor. On i.MX 93 the CM33 is on MUB, so
/// this is `MU1_B` forwarding `Secondary`.
#[test]
fn imx93_doorbell_vector_names_the_window_it_forwards() {
    let manifest = r#"
        [profile]
        chip = "mimx9352"
        shared = "./shared"
        deploy_root = "/opt/consortium"

        [endpoints]
        linux = "./app"
        cm33  = "./firmware"

        [[ipc.channel]]
        name          = "sensor"
        doorbell      = "mu1"
        pattern       = "memory"
        primary       = "linux"
        secondary     = "cm33"
        party.linux   = { chan = 0, type = "SensorData" }
        party.cm33    = { chan = 1, type = "MotionControl" }
        config.memory = { base = 0x00480000, length = 0x4000 }
        mtu           = 128
    "#;
    let ir = analyze(manifest);
    let tokens = ir
        .vectors
        .doorbells
        .vectors(&cm33(), "::consortium_hal_imx9")[0]
        .to_string();

    assert!(tokens.contains("fn MU1_B ()"), "{tokens}");
    assert!(
        tokens.contains(
            ":: consortium_core :: bell :: service_interrupt :: < :: \
             consortium_core :: bell :: mu :: Mu < :: consortium_core :: ipc :: \
             Secondary , 1usize > > ()"
        ),
        "{tokens}"
    );
}

/// A single-window doorbell's side marker names the core *bank*, not a
/// register window, so it must keep following the descriptor role. This is
/// what keeps the STM32 output identical across the window change.
#[test]
fn single_window_doorbell_side_still_follows_the_role() {
    let ir = lowered();
    let sensor = transceiver(&ir, "sensor");
    assert_eq!(
        sensor.doorbell_window,
        (DoorbellRingerSide::Primary, DoorbellRingerSide::Secondary)
    );
}

/// The i.MX 93 CM33 runs from TCM rather than a DDR carveout, so its
/// windows carry `reserve: false` and the pipeline still gets a complete
/// memory contract — without one, `csti build` fails outright at
/// `write_generated_memory_x`.
#[test]
fn imx93_cm33_remoteproc_lowers_to_a_tcm_layout() {
    let manifest = r#"
        [profile]
        chip = "mimx9352"
        shared = "./shared"
        deploy_root = "/opt/consortium"

        [endpoints]
        linux = "./app"
        cm33  = "./firmware"

        [[ipc.channel]]
        name          = "sensor"
        doorbell      = "mu1"
        pattern       = "memory"
        primary       = "linux"
        secondary     = "cm33"
        party.linux   = { chan = 0, type = "SensorData" }
        party.cm33    = { chan = 1, type = "MotionControl" }
        config.memory = { base = 0x00480000, length = 0x4000 }
        mtu           = 128
    "#;
    let ir = analyze(manifest);
    let layout = &ir.linux.memory.remoteproc[&"cm33".parse().unwrap()];

    assert_eq!(layout.compatible, "fsl,imx93-cm33");
    assert!(layout.secure_stage);
    assert_eq!(layout.vector.window.origin, 0x0FFE_2000);
    assert_eq!(layout.flash.end(), Some(0x1000_0000));
    assert_eq!(layout.ram.origin, 0x2000_3000);
    assert_eq!(layout.ram.end(), Some(0x2000_f000));
    let upper = layout.regions.iter().find(|r| r.name == "RAM2").unwrap();
    assert_eq!(upper.window.origin, 0x2001_4000);
    assert_eq!(upper.window.end(), Some(0x2001_d000));
    assert_eq!(layout.shmem.window.origin, 0x2001_e000);
    let unsafe_ram = format!("{manifest}\n[remoteproc.cm33.ram]\nlength = 0xd000");
    assert!(compile_with_diagnostics(&unsafe_ram, Path::new("Consortium.toml")).is_err());
    // TCM is not DRAM, so nothing here is carved out of the kernel map.
    assert!(!layout.vector.window.reserve);
    assert!(!layout.flash.reserve);
    assert!(!layout.shmem.window.reserve);
    assert!(!layout.ram.reserve);

    // The contract has to render, or the firmware crate gets no `memory.x`.
    let memory_x = layout.linker_memory().unwrap().render();
    assert!(memory_x.contains("m_interrupts"), "{memory_x}");
    assert!(memory_x.contains("m_rsc_tbl_in_tcm"), "{memory_x}");

    let opted_out = analyze(&format!(
        "{manifest}\n[remoteproc.cm33]\nsecure_stage = false"
    ));
    let layout = &opted_out.linux.memory.remoteproc[&"cm33".parse().unwrap()];
    assert!(!layout.secure_stage);
    assert_eq!(layout.vector.window.origin, 0x0FFE_0000);
    assert_eq!(layout.ram.end(), Some(0x2001_e000));
    assert!(layout.regions.is_empty());
    let memory_x = layout.linker_memory().unwrap().render();
    assert!(!memory_x.contains("S_CODE"), "{memory_x}");
    assert!(!memory_x.contains("__s_stack"), "{memory_x}");
}

#[test]
fn remoteproc_defaults_and_partial_overrides_lower_once() {
    let manifest = r#"
        [profile]
        chip = "mimx9596xvt"
        shared = "./shared"
        deploy_root = "/opt/consortium"

        [endpoints]
        cm7 = "./mcu"

        [remoteproc.cm7]
        ram = { origin = 0x81000000, length = 0x00400000 }
    "#;
    let ir = analyze(manifest);
    let layout = &ir.linux.memory.remoteproc[&"cm7".parse().unwrap()];

    assert_eq!(layout.flash.origin, 0x8000_1000);
    assert_eq!(layout.flash.length, 0x007f_f000);
    assert_eq!(layout.ram.origin, 0x8100_0000);
    assert_eq!(layout.ram.length, 0x0040_0000);
    assert_eq!(layout.vector_section, ".interrupts");
    assert_eq!(layout.vector_placement, VectorPlacement::Flash);
    assert_eq!(layout.vector.name, "m_interrupts");
    assert_eq!(layout.vector.window.length, 0x1000);
    assert_eq!(layout.shmem.name, "m_rsc_tbl_in_dram");
    assert_eq!(layout.shmem.window.origin, 0x8822_0000);
    let memory = layout.linker_memory().unwrap().render();
    assert!(memory.contains("m_interrupts (rx) : ORIGIN = 0x80000000, LENGTH = 0x1000"));
    assert!(memory.contains("FLASH (rx) : ORIGIN = 0x80000000, LENGTH = 0x800000"));
    assert!(memory.contains("_stext = 0x80001000;"));
    assert!(memory.contains("RAM (rwx) : ORIGIN = 0x81000000, LENGTH = 0x400000"));
    assert!(memory.contains("m_rsc_tbl_in_dram (rw) : ORIGIN = 0x88220000"));
    assert!(memory.contains("} > m_rsc_tbl_in_dram\n} INSERT AFTER .rodata;"));
}

#[test]
fn stm32mp2_links_vectors_at_the_remoteproc_origin() {
    for chip in ["stm32mp235fak3", "stm32mp257fak3"] {
        let stm = analyze(&format!(
            r#"
            [profile]
            chip = "{chip}"
            shared = "./shared"
            deploy_root = "/opt/consortium"

            [endpoints]
            cm33 = "./mcu"
        "#,
        ));
        let stm_layout = &stm.linux.memory.remoteproc[&"cm33".parse().unwrap()];
        assert_eq!(stm_layout.vector_section, ".isr_vectors");
        // cortex-m-rt puts the vector table at ORIGIN(FLASH). Reserve its first
        // page for the vectors while preserving the declared code address.
        assert_eq!(stm_layout.vector_placement, VectorPlacement::Flash);
        let stm_memory = stm_layout.linker_memory().unwrap().render();
        assert!(stm_memory.contains("NS_VECTOR_TBL (rwx) : ORIGIN = 0x80100000, LENGTH = 0x1000"));
        assert!(stm_memory.contains("FLASH (rx) : ORIGIN = 0x80100000, LENGTH = 0x800000"));
        assert!(stm_memory.contains("_stext = 0x80101000;"));
        assert!(stm_memory.contains("SHMEM (rwx) : ORIGIN = 0x812f7000, LENGTH = 0x1000"));
        assert!(stm_memory.contains("RAM (rwx) : ORIGIN = 0x80a00000, LENGTH = 0x100000"));
        assert!(!stm_memory.contains("VIRTIO_SHMEM"));
        assert!(stm_memory.contains("} > SHMEM\n} INSERT AFTER .rodata;"));
    }
}

#[test]
fn example_memory_x_files_match_structured_layouts() {
    let cases = [
        (
            include_str!("../../../../examples/melt-pot/imx95/Consortium.toml"),
            "cm7",
            include_str!("../../../../examples/melt-pot/imx95/mcu/memory.x"),
        ),
        (
            include_str!("../../../../examples/melt-pot/imx93/Consortium.toml"),
            "cm33",
            include_str!("../../../../examples/melt-pot/imx93/mcu/memory.x"),
        ),
        (
            include_str!("../../../../examples/melt-pot/stm32mp25/Consortium.toml"),
            "cm33",
            include_str!("../../../../examples/melt-pot/stm32mp25/mcu/memory.x"),
        ),
    ];
    for (manifest, core, expected) in cases {
        let ir = analyze(manifest);
        let layout = &ir.linux.memory.remoteproc[&core.parse().unwrap()];
        assert_eq!(layout.linker_memory().unwrap().render(), expected);
    }
}

#[test]
fn rejects_party_without_endpoint() {
    // `secondary = "cm33"` names a party with no `[party.cm33]` endpoint.
    let manifest = r#"
        [profile]
        chip = "stm32mp257fak3"
        shared = "./shared"
        deploy_root = "/opt/consortium"

        [[ipc.channel]]
        name = "solo"
        doorbell = "ipcc1"
        pattern = "memory"
        primary = "linux"
        secondary = "cm33"
        party.linux = { chan = 0, type = "Ping" }
        config.memory = { base = 0x00040000, length = 0x00008000 }
        mtu = 128
    "#;

    let error = compile_with_diagnostics(manifest, Path::new("Consortium.toml")).unwrap_err();
    assert!(error.to_string().contains("has no matching"));
}

#[test]
fn bella_collects_doorbell_channels_and_core_irqs() {
    let ir = lowered();

    let ipcc1 = ir
        .vectors
        .doorbells
        .bells
        .iter()
        .find(|bell| bell.name == "ipcc1")
        .expect("ipcc1 doorbell");
    // ipcc1 carries the primary (linux, chan 0) and secondary (cm33, chan 1).
    assert!(ipcc1.channels.contains(&0));
    assert!(ipcc1.channels.contains(&1));
    assert_eq!(ipcc1.id, Some(1));
    // cm33's NVIC line is sourced from the chip database, and lowering
    // resolves its name through the bundled chip map.
    assert_eq!(ipcc1.irq[&cm33()].number, 171);
    assert_eq!(ipcc1.irq[&cm33()].variant.as_deref(), Some("IPCC1_RX"));

    let ipcc2 = ir
        .vectors
        .doorbells
        .bells
        .iter()
        .find(|bell| bell.name == "ipcc2")
        .expect("ipcc2 doorbell");
    assert!(ipcc2.irq.contains_key(&cm0p()));
}

#[test]
fn lowers_dbg_ring_with_non_secure_alias_and_env() {
    let ir = lowered();

    // The example declares `[dbg.cm33]` at canonical 0x0006_2000; cm33 sees
    // SRAM through the non-secure alias (0x2000_0000), so its logger embeds
    // 0x2006_2000.
    let ring = ir.cores.debug.ring(cm33()).expect("cm33 has a debug ring");
    assert_eq!(ring.base, 0x2006_2000);
    assert_eq!(ring.length, 0x2000);
    assert_eq!(ring.mtu, 64);
    assert!(ir.cores.debug.ring(cm0p()).is_none());

    // The logger is handed that resolved ring, not a build-time variable.
    let init = rust::initialize(&ir, cm33(), &syn::parse_quote!(::melt_pot_shared)).to_string();
    assert!(
        init.contains("ConsortiumLogger :: init ((537272320usize) as * mut u8 , 8192u16)"),
        "{init}"
    );
}

#[test]
fn lowered_ir_emits_valid_rust() {
    let ir = lowered();
    let uio = quote::format_ident!("uio");
    let ty_crate: syn::Path = syn::parse_str("::shared").unwrap();

    let tokens = crate::emit::rust::ipc::initialize_instances(
        &ir.cores.ipc,
        VisibleCore::Ap,
        &uio,
        &ty_crate,
        &ir.cores.peripherals.hal_crate,
        &[],
    );
    syn::parse_file(&tokens.to_string()).expect("lowered ShmNode is valid Rust");

    // The full AP resource entry point must parse as a complete module.
    let ap = rust::initialize(&ir, VisibleCore::Ap, &ty_crate);
    let ap_file = syn::parse_file(&ap.to_string()).expect("lowered AP init module is valid Rust");
    let ap_src = ap.to_string();
    assert!(ap_src.contains("channels !"));
    assert!(ap_src.contains("impl_channel !"));
    let (_, init) = ap_src.split_once("fn init").unwrap();
    let install = init.find("__consortium_install_channels").unwrap();
    let take = init.find("Channels :: take").unwrap();
    assert!(install < take && !init[..take].contains(". await"));
    assert!(tokens.to_string().contains("bind_service"));
    assert!(ap_src.contains("Config"));
    assert!(ap_src.contains("Peripherals"));
    assert!(!ap_src.contains("impl Drop for Peripherals"));
    assert!(!ap_src.contains("impl Drop for Channels"));
    // The example declares `[dbg.cm33]`, so the host console is woven in.
    assert!(ap_src.contains("dbg_console :: spawn"));
    // AP platform resource construction remains fallible.
    assert!(ap_src.contains("ConsortiumInitError"));
    let _ = ap_file;

    // A controller core emits a Secondary instance and synchronous init.
    let cm = rust::initialize(&ir, cm33(), &ty_crate);
    let cm_src = cm.to_string();
    syn::parse_file(&cm_src).expect("lowered controller init module is valid Rust");
    assert!(cm_src.contains("fn init"));
    assert!(!cm_src.contains("async fn init"));
    assert!(cm_src.contains("Secondary"));

    let bella = ir
        .vectors
        .doorbells
        .nvic_enable(&cm33(), &ir.cores.peripherals.hal_crate)
        .expect("cm33 has doorbell irqs");
    let wrapped = quote::quote! { fn _f() { #bella } };
    syn::parse_file(&wrapped.to_string()).expect("lowered Bella is valid Rust");
}

#[test]
fn cached_window_does_not_leave_gap_in_mpu_region_numbers() {
    let manifest = r#"
        [profile]
        chip = "mimx9596xvt"
        shared = "./shared"
        deploy_root = "/opt/consortium"

        [[ipc.channel]]
        name = "cached"
        doorbell = "mu7"
        pattern = "memory"
        primary = "linux"
        secondary = "cm7"
        party.linux = { chan = 0, type = "Ping" }
        party.cm7 = { chan = 1, type = "Pong" }
        config.memory = { base = 0x88300000, length = 0x4000 }
        config.cache = true
        mtu = 128

        [[ipc.channel]]
        name = "uncached"
        doorbell = "mu7"
        pattern = "memory"
        primary = "linux"
        secondary = "cm7"
        party.linux = { chan = 2, type = "Ping" }
        party.cm7 = { chan = 3, type = "Pong" }
        config.memory = { base = 0x88304000, length = 0x4000 }
        mtu = 128
    "#;
    let ir = analyze(manifest);
    let ty_crate: syn::Path = syn::parse_str("::shared").unwrap();
    let cm7 = VisibleCore::Mcore(McoreName::Cm7);
    let source = rust::initialize(&ir, cm7, &ty_crate).to_string();

    let disable_cache = source
        .split("disable_cache")
        .nth(1)
        .expect("uncached window emits an MPU carveout");
    assert!(disable_cache.contains("0u8"));
    assert!(!disable_cache.contains("1u8"));
    assert_eq!(source.matches("enable_dcache").count(), 1);
}

#[test]
fn lowers_shared_irqsteer_outputs_and_edma_error_handlers() {
    let manifest = r#"
        [profile]
        chip = "mimx95294avzxn"
        shared = "./shared"
        deploy_root = "/opt/consortium"

        [peripheral.lpspi9]
        owner = "cm7"
        clock = { expect = 24_000_000, check = false }

        [peripheral.edma5_2_ch0]
        owner = "cm7"

        [peripheral.edma5_2_ch1]
        owner = "cm7"

        [peripheral.edma5_3_ch0]
        owner = "cm7"

        [peripheral.edma5_3_ch1]
        owner = "cm7"

        [peripheral.edma5_3_ch2]
        owner = "cm7"
    "#;
    let ir = analyze(manifest).cores.peripherals;
    let bindings = ir.bindings(cm7()).to_string();

    assert_eq!(bindings.matches("fn IRQSTEER_2").count(), 1);
    assert_eq!(bindings.matches("irqsteer :: pending (2u8)").count(), 1);
    assert_eq!(bindings.matches("130u16 =>").count(), 1);
    assert_eq!(bindings.matches("131u16 =>").count(), 1);
    assert_eq!(bindings.matches("fn IRQSTEER_11").count(), 1);
    assert_eq!(bindings.matches("DMA5_2_0_1 =>").count(), 1);
    assert_eq!(bindings.matches("DMA5_2_ERROR =>").count(), 1);
    for instance in &ir.instances {
        assert!(bindings.contains(&format!("peripherals :: {} >", instance.singleton)));
    }
    let nvic = ir.nvic(cm7()).to_string();
    assert!(nvic.contains("Interrupt :: IRQSTEER_11"));
    assert!(!nvic.contains("Interrupt :: LPSPI9"));
    assert!(!nvic.contains("nvic :: enable"));
}

/// A steered source has no NVIC line or vector of its own, so generated
/// bring-up refuses it, naming its routing; a direct line passes.
#[test]
fn steered_doorbell_interrupts_are_refused() {
    let map = crate::chipmap::load("imx95", "cm7").unwrap();
    let msgintr1 = map.irq("MSGINTR1").unwrap();
    let err = refuse_steered_doorbell(&map, msgintr1, "doorbell 'probe'", &cm7()).unwrap_err();
    let message = err.to_string();
    assert!(
        message.contains("doorbell 'probe' raises 'MSGINTR1'"),
        "{message}"
    );
    assert!(
        message.contains("input 12, output 0, NVIC line 224"),
        "{message}"
    );

    let mu7_b = map.irq("MU7_B").unwrap();
    assert!(refuse_steered_doorbell(&map, mu7_b, "doorbell 'sensor'", &cm7()).is_ok());
}

fn analyze(source: &str) -> Analyses {
    let frozen = compile_with_diagnostics(source, Path::new("Consortium.toml")).unwrap();
    compute(&frozen).unwrap()
}

#[test]
fn imx95_systick_reads_the_m7_root_and_frees_lpit1() {
    let source = include_str!("../../tests/configs/imx95/Consortium.toml")
        .replace("[profile]", "[profile]\ntime_driver = \"systick\"");
    let analyses = analyze(&source);
    let clocks = &analyses.scmi_clocks[&cm7()];
    // imx-sm `CLOCK_ROOT_M7` + `CLOCK_NUM_SRC` (SUP-D5.1).
    assert_eq!(clocks.reads.get(&95).map(String::as_str), Some("m7"));
    // LPIT1's BUSAON root is read only for the LPIT1 time driver.
    assert!(!clocks.reads.contains_key(&43), "{:?}", clocks.reads);
}

#[test]
fn only_a_linux_hosted_rpmsg_bus_requests_a_vdev() {
    let base = r#"
        [profile]
        chip = "stm32mp257fak3"
        shared = "./shared"
        deploy_root = "/opt/consortium"
        [endpoints]
        cm33 = "./mcu"
    "#;
    let channel = r#"
        [[ipc.channel]]
        name = "echo"
        doorbell = "ipcc1"
        pattern = "rpmsg"
        primary = "linux"
        secondary = "cm33"
        party.linux = { type = "Command", foreign = true }
        party.cm33 = { type = "SensorReading" }
        mtu = 496
    "#;
    assert!(!analyze(base).linux.memory.remoteproc[&cm33()].rpmsg);
    let source = format!("{base}{channel}");
    let ir = analyze(&source);
    assert!(ir.linux.memory.remoteproc[&cm33()].rpmsg);
    assert!(ir.cores.ipc.transceivers().is_empty());
    assert!(ir.linux.uio.devices.is_empty());
    for invalid in [
        source.replace("linux", "cm0p"),
        source.replace("cm33", "linux"),
        source.replace("ipcc1", "hsem"),
        source.replace("496", "497"),
        format!("{source}\nconfig.memory = {{ base = 0x00060000, length = 0x4000 }}"),
        format!(
            "{source}{}",
            channel.replace("rpmsg", "memory").replace("echo", "other")
        ),
    ] {
        assert!(
            compile_with_diagnostics(&invalid, Path::new("Consortium.toml")).is_err(),
            "{invalid}"
        );
    }
}

fn rpmsg_manifest(chip: &str, core: &str, block: &str, foreign: &str) -> String {
    let mut src = format!(
        r#"[profile]
chip="{chip}"
shared="./shared"
deploy_root="/opt"
[endpoints]
"#
    );
    for party in ["linux", core] {
        if foreign != party {
            src.push_str(&format!("{party}='./{party}'\n"))
        }
    }
    src.push_str(&format!(
        r#"[remoteproc.{core}]
index=2
[[ipc.channel]]
name="sensor"
pattern="rpmsg"
doorbell="{block}"
primary="linux"
secondary="{core}"
mtu=495
party.linux={{type="Command", foreign={}}}
party.{core}={{type="Reading", foreign={}}}
"#,
        foreign == "linux",
        foreign == core
    ));
    if foreign == core {
        src.push_str("config.service='vendor'\n")
    }
    src
}

#[test]
fn rpmsg_generated_roles() {
    use std::fmt::Write;
    let mut output = String::new();
    for (chip, core, block) in [
        ("mimx9352xvv", "cm33", "mu1"),
        ("mimx9596xvt", "cm7", "mu7"),
        ("stm32mp257fak3", "cm33", "ipcc1"),
    ] {
        for foreign in ["none", "linux", core] {
            let src = rpmsg_manifest(chip, core, block, foreign);
            let frozen = compile_with_diagnostics(&src, Path::new("Consortium.toml")).unwrap();
            let a = frozen.analyses().unwrap();
            assert!(a.linux.uio.devices.is_empty());
            let kernel = crate::emit::bsp::kernel_fragment(&frozen).unwrap().render();
            for key in [
                "CONFIG_REMOTEPROC",
                "CONFIG_RPMSG_VIRTIO",
                "CONFIG_RPMSG_CHAR",
                if block == "ipcc1" {
                    "CONFIG_STM32_IPCC"
                } else {
                    "CONFIG_IMX_MBOX"
                },
            ] {
                assert!(kernel.contains(key), "{kernel}")
            }
            writeln!(output, "{chip} {block} foreign={foreign}").unwrap();
            let remote = core.parse().unwrap();
            for side in [VisibleCore::Ap, remote] {
                if (side == remote && foreign == core)
                    || (side == VisibleCore::Ap && foreign == "linux")
                {
                    continue;
                }
                let rust = crate::render(rust::initialize(
                    a,
                    side,
                    &syn::parse_str("::shared").unwrap(),
                ))
                .unwrap();
                assert!(rust.contains("channels::SENSOR"));
                if side == remote {
                    if block == "mu1" {
                        assert!(rust.contains("rpmsg_table_veneers!"));
                        assert!(rust.contains("0xa4000000") && rust.contains("0xa4020000"));
                        assert!(!rust.contains("rsc_table::rpmsg()"));
                    }
                    assert!(rust.contains("__CONSORTIUM_RPMSG.service_interrupt()"));
                    writeln!(output, "MPU {:x?}", a.cores.controllers[&remote].uncached).unwrap();
                }
                for line in rust.lines().map(str::trim).filter(|l| {
                    [
                        "SENSOR, ::shared",
                        "Params::",
                        "Linux::new",
                        "channel(256",
                        "let mailbox:",
                        "__CONSORTIUM_RPMSG.service_interrupt",
                        "type __RpmsgHw",
                    ]
                    .iter()
                    .any(|s| l.contains(s))
                }) {
                    writeln!(output, "{line}").unwrap();
                }
            }
        }
    }
    insta::assert_snapshot!(output);
}

#[test]
fn rpmsg_addresses_and_invalid_settings() {
    let source = rpmsg_manifest("stm32mp257fak3", "cm33", "ipcc1", "none");
    let channel = &source[source.find("[[ipc.channel]]").unwrap()..];
    let fixed = channel.replace("sensor", "fixed") + "config.address=256\n";
    let a = analyze(&format!(
        "{source}{fixed}{}",
        channel.replace("sensor", "alpha")
    ));
    assert_eq!(
        a.linux
            .rpmsg
            .iter()
            .map(|c| (c.name.as_str(), c.address))
            .collect::<Vec<_>>(),
        [
            ("alpha", Some(257)),
            ("fixed", Some(256)),
            ("sensor", Some(258))
        ]
    );
    let overlap = source.replace("index=2", "index=2\nshmem.origin=0x812f8000");
    let error = compile_with_diagnostics(&overlap, Path::new("Consortium.toml"))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("RPMsg reservation"), "{error}");
    let mut code = crate::render(rust::initialize(
        &a,
        cm33(),
        &syn::parse_str("::shared").unwrap(),
    ))
    .unwrap();
    code.retain(|c| !c.is_whitespace());
    assert_eq!(code.matches("static__CONSORTIUM_RPMSG:").count(), 1);
    assert_eq!(
        code.matches("__CONSORTIUM_RPMSG.service_interrupt()")
            .count(),
        1
    );
    assert_eq!(code.matches("__rpmsg_device().await?.channel(").count(), 3);
    for bad in [
        source.replace("495", "496"),
        source.replace(
            "primary=\"linux\"\nsecondary=\"cm33\"",
            "primary='cm33'\nsecondary='linux'",
        ),
        source.replace("foreign=false", "foreign=true"),
        source.replace("Reading\", foreign=false", "Reading\", foreign=true"),
        source.replace("Reading\",", "Reading\",chan=0,"),
        source.replace("Command\",", "Command\",ack_chan=1,"),
        source.replace("linux='./linux'", ""),
        source.replace("Command", "*mut u8"),
        format!("{source}config.address=53"),
        format!("{source}config.address=1024"),
        format!("{source}config.address=256\n{fixed}"),
        format!("{source}config.service=''"),
        format!("{source}config.buffers=4"),
        format!("{source}config.ack=false"),
        format!("{source}config.cache=false"),
    ] {
        assert!(
            compile_with_diagnostics(&bad, Path::new("Consortium.toml")).is_err(),
            "{bad}"
        );
    }
}
