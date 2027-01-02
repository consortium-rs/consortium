// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// SPDX-License-Identifier: Apache-2.0

//! Lowers the resolved CM33 resources into the secure reset stage's ABI.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use consortium_data::{
    chipmap::{ChipMap, ClockGate, IrqEntry, PeripheralEntry},
    signal::Mux,
};
use consortium_data::{
    config::{
        PadConfig, VisibleCore,
        pin::{Bias, Drive, Speed},
    },
    database::{ChipDatabase, TrdcController, TrdcMbc, TrdcMemory},
};
use proc_macro2::{Span, TokenStream};
use quote::quote;

use crate::{
    CfgError,
    analysis::{VectorTable, memory_layout::imx93_nsc_bytes},
    emit::rust::executor::Executor,
    ir::{
        Function, Owner, PlatformUser, Resource, ResourceId, ResourceInfo, ResourceKey, SystemIr,
    },
    resolve::secure_stage,
};

type Op = [u32; 3];
type Ops = BTreeMap<u32, (u32, u32)>;

const SECURE_ALIAS_OFFSET: u32 = 0x1000_0000;
const NVIC_ITNS: u32 = 0xe000_e380;
/// `CLOCK_ROOTn_CONTROL` stride in CCM.
const CCM_ROOT_STRIDE: u32 = 0x80;

#[derive(Debug)]
pub(crate) struct Plan {
    breadcrumbs: Option<u32>,
    policy: Op,
    /// Accesses Linux and other bus masters lose at reset.
    close: Vec<Op>,
    grants: Vec<Op>,
    sau: Vec<Op>,
    core: Vec<Op>,
    ocram: Vec<Op>,
    clocks: Vec<(u32, Op)>,
    /// Each LPCG key's CCM root (`CLOCK_ROOTn_CONTROL` offset), for the keys
    /// whose peripheral has one in the chip dump. The first claim turns it on.
    roots: BTreeMap<u32, u32>,
    pads: Vec<Pad>,
}

#[derive(Debug)]
struct Pad {
    mux_offset: u32,
    mux: u32,
    daisy: u32,
    ctl: u32,
    ctl_offset: u32,
    ctl_mask: u32,
    gpio: Op,
    gpio_trdc: [u32; 2],
    icns: u32,
}

pub(crate) fn plan(
    ir: &SystemIr,
    vectors: &VectorTable,
    executors: &HashMap<VisibleCore, Vec<Executor>>,
) -> Result<Option<(VisibleCore, Plan)>, CfgError> {
    let Some((core, stage)) = ir.functions().iter().find_map(|function| match function {
        Function::SecureStage { core, regions } => Some((*core, regions)),
        _ => None,
    }) else {
        return Ok(None);
    };

    let database = &ir.target().database;
    let map = ir
        .target()
        .chipmap(core)?
        .expect("i.MX 93 has a CM33 chip map");
    let owner = Owner::Core(core);
    let ccm = map.peripheral("CCM_CTRL").expect("i.MX 93 has CCM");
    let mut ccm_blocks = blocks(database, (ccm.base, 1));
    let [(ccm, block)] = ccm_blocks.as_mut_slice() else {
        return Err(err("CCM", "expected one TRDC block"));
    };
    let ro_policy = (0..8)
        .find(|index| !ccm.mbc.reserved_glbac.contains(index))
        .ok_or_else(|| err("CCM", "the TRDC MBC has no free read-only GLBAC policy"))?;
    let policy = [
        ccm.mbc_base() + 0x20 + 4 * u32::from(ro_policy),
        u32::MAX,
        // Keep secure RW across warm restart. Non-secure CCM and
        // ANATOP clients retain read-only access in both privilege levels.
        0x6644,
    ];
    let ccm_grant = ccm.op(*block, Some(ro_policy));

    // ANATOP contains the programmable audio and video PLLs in one block.
    // Give the CCM reader the same read-only policy there.
    let audio_pll = peripheral(map, "AUDIOPLL")?;
    let analog = blocks(database, (audio_pll.base, 1));
    let [(bank, index)] = analog.as_slice() else {
        return Err(err("ANATOP", "expected one TRDC block"));
    };
    if bank.mbc_base() != ccm.mbc_base() {
        return Err(err(
            "ANATOP",
            "expected the CCM read-only policy in the same MBC",
        ));
    }
    let analog_grant = bank.op(*index, Some(ro_policy));

    let mut tcm = Ops::new();
    let mut ocram = Ops::new();
    let mut breadcrumbs = None;
    let mut irqs = BTreeSet::new();
    let mut clocks = BTreeMap::<u32, (Option<u32>, Ops)>::new();
    let mut gpio_pads = BTreeMap::new();
    let mut force_input = BTreeSet::new();
    let mut pad_ids = Vec::new();
    // GPIO pins whose edges interrupt this core, through their port's
    // interrupt 1 (SUP-D1).
    let edge_pins: BTreeSet<ResourceId> = ir
        .functions()
        .iter()
        .filter_map(|function| match function {
            Function::Gpio(gpio) if gpio.interrupt.is_some() => Some(gpio.pin),
            _ => None,
        })
        .collect();

    for function in ir.functions() {
        match function {
            Function::Remoteproc {
                core: remote,
                regions,
            } if *remote == core => {
                for &region in regions {
                    let resource = &ir[region];
                    let window = secure_stage::address(database, map, resource)
                        .flatten()
                        .expect("Session validated the remoteproc region");
                    add_memory(
                        database,
                        window,
                        resource,
                        &mut tcm,
                        &["code_tcm", "system_tcm"],
                    )?;
                }
            }
            Function::IpcChannel(channel) => {
                let Some(endpoint) = channel.endpoints.iter().find(|ep| ep.party.core() == core)
                else {
                    continue;
                };
                let resource = &ir[channel.memory];
                let window = secure_stage::address(database, map, resource)
                    .flatten()
                    .expect("Session validated the IPC window");
                add_memory(database, window, resource, &mut ocram, &["OCRAM"])?;
                // Use the active endpoint's window, never the AP side of the MU.
                let resource = &ir[endpoint.window];
                let (base, len) = secure_stage::address(database, map, resource)
                    .flatten()
                    .expect("Session validated the MU window");
                let entry = map
                    .peripheral_entries()
                    .find(|entry| entry.kind() == "mu" && entry.base == base)
                    .ok_or_else(|| err_for(resource, "no matching MU in the CM33 map"))?;
                add_clock(database, resource, entry, (base, len), &mut clocks)?;
            }
            Function::Wired {
                core: owner,
                dma: Some((_, memory)),
                ..
            } if *owner == core => {
                let resource = &ir[*memory];
                let window = secure_stage::address(database, map, resource)
                    .flatten()
                    .expect("validated UART DMA window");
                add_memory(database, window, resource, &mut ocram, &["OCRAM"])?;
            }
            Function::DebugRing {
                core: debug_core,
                memory,
                ..
            } if *debug_core == core => {
                let resource = &ir[*memory];
                let window = secure_stage::address(database, map, resource)
                    .flatten()
                    .expect("Session validated the debug window");
                add_memory(database, window, resource, &mut ocram, &["OCRAM"])?;
                breadcrumbs = Some(window.0);
            }
            Function::Driver(driver) if ir[driver.instance].grants[0].owner == owner => {
                let name = driver.name.to_ascii_uppercase();
                if name.starts_with("LPI2C") || name.starts_with("I3C") {
                    force_input.extend(driver.pins.iter().map(|(_, id)| *id));
                }
            }
            _ => {}
        }
    }

    // Doorbell vectors use the raw line resolved for the selected MU party.
    irqs.extend(vectors.doorbells.bells.iter().filter_map(|bell| {
        bell.irq
            .get(&core)
            .and_then(|line| u16::try_from(line.number).ok())
    }));

    // An `[executor.*]` line is raised by nothing but the executor's own pend, so
    // no resource routes it. Left secure, the non-secure firmware's enable, priority
    // and pend writes to it are ignored and the executor never runs (FRDM-IMX93,
    // 2026-12-21). `resolve::executor` already refused steered lines.
    for executor in executors.get(&core).into_iter().flatten() {
        let irq = map
            .irq(&executor.interrupt)
            .expect("resolve::executor checked the executor's line");
        irqs.insert(nvic_line(map, irq));
    }

    for (index, resource) in ir.resources().iter().enumerate() {
        if !resource.grants.iter().any(|grant| {
            grant.owner == owner || grant.owner == Owner::Platform(PlatformUser::TimeDriver)
        }) {
            continue;
        }
        match (&resource.key, &resource.info) {
            (ResourceKey::Peripheral(name) | ResourceKey::GpioPort(name), _) => {
                let entry = peripheral(map, name)?;
                add_clock(database, resource, entry, (entry.base, 1), &mut clocks)?;
                irqs.extend(entry.irqs.iter().map(|line| nvic_line(map, &line.irq)));
            }
            (ResourceKey::DoorbellWindow { block, .. }, _)
                if ir
                    .rpmsg
                    .iter()
                    .any(|link| link.bus.doorbell.eq_ignore_ascii_case(block)) =>
            {
                let (base, len) = secure_stage::address(database, map, resource)
                    .flatten()
                    .expect("validated MU window");
                let entry = map
                    .peripheral_entries()
                    .find(|p| p.kind() == "mu" && p.base == base)
                    .ok_or_else(|| err_for(resource, "missing RPMsg MU window"))?;
                add_clock(database, resource, entry, (base, len), &mut clocks)?;
            }
            (ResourceKey::DmaChannel(name), _) => {
                let channel = map
                    .edma_channel(name)
                    .ok_or_else(|| err_for(resource, "no eDMA channel geometry"))?;
                let entry = peripheral(map, channel.controller)?;
                let stride = match channel.controller {
                    "DMA3" => 0x1_0000,
                    // As in the HAL: NXP's register header wrongly says 0x1000.
                    "DMA4" => 0x8000,
                    _ => return Err(err_for(resource, "no i.MX 93 eDMA channel stride")),
                };
                let channel_base = entry.base + 0x1_0000 + u32::from(channel.index) * stride;
                add_clock(database, resource, entry, (entry.base, 1), &mut clocks)?;
                add_clock(
                    database,
                    resource,
                    entry,
                    (channel_base, stride),
                    &mut clocks,
                )?;
                for line in channel.completion.into_iter().chain(channel.error) {
                    irqs.insert(nvic_line(map, line));
                }
            }
            (ResourceKey::GpioPin(_), ResourceInfo::GpioPin { pad, port, line }) => {
                let entry = peripheral(map, port)?;
                // RGPIO PCNS.NSE<n> lets non-secure code drive pin n. Only the
                // secure alias can write it, and only before the port's block is
                // granted to non-secure code (claims run in that order).
                let blocks = blocks(database, (entry.base, 1));
                let [(bank, block)] = blocks.as_slice() else {
                    return Err(err_for(resource, "GPIO bank must map to one TRDC block"));
                };
                let [word, mask, _] = bank.op(*block, None);
                // ICNS.NSE1 gives interrupt 1 to non-secure code, which the
                // pin's `ICR.IRQS` selects for an edge (SUP-D1); its NVIC line
                // is routed non-secure with it.
                let icns = if edge_pins.contains(&ResourceId(index)) {
                    let line = entry
                        .irqs
                        .iter()
                        .find(|line| line.signal.as_deref() == Some("1"))
                        .ok_or_else(|| err_for(resource, "GPIO port has no interrupt 1"))?;
                    irqs.insert(nvic_line(map, &line.irq));
                    1 << 1
                } else {
                    0
                };
                gpio_pads.insert(
                    *pad,
                    (
                        [
                            entry.base + SECURE_ALIAS_OFFSET + 0x10,
                            1 << line,
                            1 << line,
                        ],
                        [word, mask],
                        icns,
                    ),
                );
            }
            (ResourceKey::Pad(_), ResourceInfo::Pad { mux, .. }) if *mux != Mux::Dedicated => {
                pad_ids.push(ResourceId(index));
            }
            _ => {}
        }
    }

    let pads = pad_ids
        .into_iter()
        .map(|id| {
            let gpio = gpio_pads.get(&id).copied();
            Pad::new(ir, id, gpio, gpio.is_some() || force_input.contains(&id))
        })
        .collect::<Result<_, _>>()?;

    let mut core_ops = vec![
        [0xe000_ed8c, 0xc00, 0xc00],     // NSACR: permit non-secure FPU access.
        [0xe000_ed24, 1 << 19, 1 << 19], // SHCSR.SECUREFAULTENA.
    ];
    let mut itns = BTreeMap::<u16, u32>::new();
    for irq in irqs {
        *itns.entry(irq / 32).or_default() |= 1 << (irq % 32);
    }
    // Write every implemented group, clearing stale routing on restarts.
    if let Some(max_irq) = map.irq_entries().map(|irq| irq.number).max() {
        core_ops.extend((0..=max_irq / 32).map(|word| {
            [
                NVIC_ITNS + 4 * u32::from(word),
                u32::MAX,
                itns.get(&word).copied().unwrap_or(0),
            ]
        }));
    }

    let sau = sau_ops(ir, stage, !ocram.is_empty())?;
    Ok(Some((
        core,
        Plan {
            breadcrumbs,
            policy,
            close: close_ops(ir, stage)?,
            grants: [ccm_grant, analog_grant]
                .into_iter()
                .chain(ops(tcm))
                .chain(ddr_grants(ir, database)?)
                .collect(),
            sau,
            core: core_ops,
            ocram: ops(ocram).collect(),
            roots: clocks
                .iter()
                .filter_map(|(&key, &(root, _))| Some((key, root?)))
                .collect(),
            clocks: clocks
                .into_iter()
                .flat_map(|(key, (_, grants))| ops(grants).map(move |op| (key, op)))
                .collect(),
            pads,
        },
    )))
}

fn peripheral<'a>(map: &'a ChipMap, name: &str) -> Result<&'a PeripheralEntry, CfgError> {
    map.peripheral(name)
        .ok_or_else(|| err(name, "missing CM33 peripheral"))
}

fn nvic_line(map: &ChipMap, irq: &IrqEntry) -> u16 {
    map.steering(irq).map_or(irq.number, |route| route.line)
}

fn err(resource: impl ToString, detail: &str) -> CfgError {
    CfgError::SecureStagePlan {
        resource: resource.to_string(),
        detail: detail.into(),
    }
}

fn err_for(resource: &Resource, detail: &str) -> CfgError {
    err(
        format!("{} ({})", resource.key, resource.grants[0].origin.path),
        detail,
    )
}

#[derive(Clone, Copy)]
struct Bank<'a> {
    trdc: &'a TrdcController,
    mbc: &'a TrdcMbc,
    memory: &'a TrdcMemory,
}

impl Bank<'_> {
    fn mbc_base(&self) -> u32 {
        self.trdc.secure_base + 0x1_0000 + u32::from(self.mbc.index) * 0x2000
    }

    fn op(&self, block: u16, policy: Option<u8>) -> Op {
        self.op_for(self.memory.did, block, policy)
    }

    /// [`op`](Self::op) for the same block as another domain sees it.
    fn op_for(&self, did: u8, block: u16, policy: Option<u8>) -> Op {
        // MEMn_CFG offsets from the MBC's DID slice (IMX93RM, TRDC PAC).
        let port = [0x40, 0x180, 0x1a8, 0x1d0][usize::from(self.memory.port)];
        let address = self.mbc_base() + u32::from(did) * 0x200 + port + u32::from(block / 8) * 4;
        let shift = (block % 8) * 4;
        if let Some(policy) = policy {
            [address, 0xf << shift, (8 | u32::from(policy)) << shift]
        } else {
            // Keep the boot policy. Revoke clears only this block's NSE bit.
            [address, 8 << shift, 8 << shift]
        }
    }
}

fn banks(database: &ChipDatabase) -> impl Iterator<Item = Bank<'_>> {
    database.platform.trdc.iter().flat_map(|trdc| {
        trdc.mbcs.iter().flat_map(move |mbc| {
            mbc.memories
                .iter()
                .map(move |memory| Bank { trdc, mbc, memory })
        })
    })
}

fn blocks(database: &ChipDatabase, (base, len): (u32, u32)) -> Vec<(Bank<'_>, u16)> {
    banks(database)
        .flat_map(|bank| {
            bank.memory
                .blocks_for(base, len)
                .into_iter()
                .flatten()
                .map(move |block| (bank, block))
        })
        .collect()
}

fn merge(ops: &mut Ops, [address, clear, set]: Op) {
    let word = ops.entry(address).or_default();
    word.0 |= clear;
    word.1 |= set;
}

fn ops(words: Ops) -> impl Iterator<Item = Op> {
    words
        .into_iter()
        .map(|(address, (clear, set))| [address, clear, set])
}

fn add_memory(
    database: &ChipDatabase,
    window: (u32, u32),
    resource: &Resource,
    grants: &mut Ops,
    allowed: &[&str],
) -> Result<(), CfgError> {
    let blocks = blocks(database, window);
    if blocks.is_empty()
        || blocks
            .iter()
            .any(|(bank, _)| !allowed.contains(&bank.memory.name.as_str()))
    {
        return Err(err_for(
            resource,
            &format!("expected a window in {}", allowed.join(" or ")),
        ));
    }
    for (bank, block) in blocks {
        merge(grants, bank.op(block, None));
    }
    Ok(())
}

fn add_clock(
    database: &ChipDatabase,
    resource: &Resource,
    entry: &PeripheralEntry,
    window: (u32, u32),
    clocks: &mut BTreeMap<u32, (Option<u32>, Ops)>,
) -> Result<(), CfgError> {
    let Some(ClockGate::Lpcg { offset, .. }) = entry.clock else {
        return Err(err_for(resource, "no LPCG key in the CM33 chip map"));
    };
    let blocks = blocks(database, window);
    if blocks.is_empty() {
        return Err(err_for(resource, "the register window has no TRDC block"));
    }
    // The functional root above the gate. Linux's `clk_disable_unused` leaves
    // every root no Linux driver holds `OFF`, so the claim turns it on
    // (FRDM-IMX93, 2026-12-21).
    let root = entry
        .clock_root
        .as_ref()
        .and_then(|root| root.index)
        .map(|index| u32::from(index) * CCM_ROOT_STRIDE);
    let (known, ops) = clocks.entry(offset).or_insert((root, Ops::new()));
    if *known != root {
        return Err(err_for(
            resource,
            "two resources on one LPCG gate name different CCM roots",
        ));
    }
    for (bank, block) in blocks {
        merge(ops, bank.op(block, None));
    }
    Ok(())
}

/// Take the stage's RAM and the M33's ELE mailbox away from Linux.
///
/// TF-A opens both to the domains below. Clearing a block's NSE bit leaves only
/// secure accesses, which Linux cannot make. ELE has a domain of its own and keeps
/// its access. Shown on the FRDM-IMX93 on 2027-01-02, also across a stop and start.
fn close_ops(ir: &SystemIr, stage: &[ResourceId; 2]) -> Result<Vec<Op>, CfgError> {
    /// The A55 cores.
    const LINUX: u8 = 3;
    /// The other SoC bus masters, which Linux programs.
    const SOC_MASTERS: u8 = 10;
    /// `MBC0_DOM3_MEM1_BLK_CFG_W0` from TRDC_A's MBC0: Linux's view of the ELE window at
    /// `0x4750_0000`, in 64 KiB blocks. The M33's mailbox `0x4754_0000` is block 4.
    /// Linux's own mailbox is block 2.
    const LINUX_ELE_WINDOW: u32 = LINUX as u32 * 0x200 + 0x180;
    const M33_MAILBOX: u32 = 8 << (4 * 4);

    let database = &ir.target().database;
    let ResourceInfo::RemoteprocMemory { origin, length, .. } = ir[stage[1]].info else {
        unreachable!("secure-stage RAM is a resolved remoteproc resource");
    };
    let window = (
        u32::try_from(origin).expect("system TCM is 32-bit"),
        u32::try_from(length).expect("system TCM is 32-bit"),
    );
    let mut words = Ops::new();
    for (bank, block) in blocks(database, window) {
        for did in [LINUX, SOC_MASTERS] {
            let [address, bits, _] = bank.op_for(did, block, None);
            merge(&mut words, [address, bits, 0]);
        }
    }
    if words.is_empty() {
        return Err(err("S_RAM", "the secure RAM has no TRDC block"));
    }
    let trdc = database
        .platform
        .trdc
        .iter()
        .find(|trdc| trdc.name == "TRDC_A")
        .ok_or_else(|| err("ELE mailbox", "the chip database has no AONMIX TRDC"))?;
    merge(
        &mut words,
        [
            trdc.secure_base + 0x1_0000 + LINUX_ELE_WINDOW,
            M33_MAILBOX,
            0,
        ],
    );
    Ok(ops(words).collect())
}

/// Give non-secure firmware the RPMsg rings and pool in DDR, and nothing else there.
///
/// TF-A covers all of DRAM with one secure-only region for the CM33 (DID 2,
/// region 0 of the NICMIX TRDC's MRC). An access that hits overlapping regions is
/// refused if any of them denies it (IMX93RM 22.3.6.2), so a window cannot be
/// opened inside that region. These two regions replace it instead. The secure
/// stage itself runs from TCM and never touches DDR.
fn ddr_grants(ir: &SystemIr, database: &ChipDatabase) -> Result<Vec<Op>, CfgError> {
    /// MRC0 follows the four 8 KiB MBCs. DID slices are 0x100 bytes after a
    /// 0x40-byte header, with two words per region descriptor.
    const DID2_REGIONS: u32 = 0x1_8000 + 0x40 + 2 * 0x100;
    const GRANULE: u32 = 0x4000;
    const VLD_NSE: u32 = 1 | 1 << 4;

    let Some(link) = ir.rpmsg.iter().find(|link| !link.remote_foreign) else {
        return Ok(Vec::new());
    };
    let trdc = database
        .platform
        .trdc
        .iter()
        .find(|trdc| trdc.name == "TRDC_N")
        .ok_or_else(|| err("RPMsg", "the chip database has no NICMIX TRDC"))?;
    let [tx, rx, pool] = link.bus.windows;
    let mut result = Vec::new();
    for (index, (base, end)) in [
        (tx.base, rx.base + rx.length),
        (pool.base, pool.base + pool.length),
    ]
    .into_iter()
    .enumerate()
    {
        if !base.is_multiple_of(GRANULE) || !end.is_multiple_of(GRANULE) {
            return Err(err(
                "RPMsg",
                "DDR windows must be 16 KiB aligned for the TRDC",
            ));
        }
        let descriptor = trdc.secure_base + DID2_REGIONS + 8 * index as u32;
        // GLBAC0 is TF-A's read/write policy for this port.
        result.push([descriptor, u32::MAX, base]);
        result.push([descriptor + 4, u32::MAX, (end - GRANULE) | VLD_NSE]);
    }
    Ok(result)
}

fn sau_ops(ir: &SystemIr, stage: &[ResourceId; 2], has_ocram: bool) -> Result<Vec<Op>, CfgError> {
    let database = &ir.target().database;
    let ResourceInfo::RemoteprocMemory { origin, length, .. } = ir[stage[0]].info else {
        unreachable!("secure-stage code is a resolved remoteproc resource");
    };
    let code = banks(database)
        .find(|bank| bank.memory.name == "code_tcm")
        .expect("i.MX 93 TRDC geometry covers code TCM")
        .memory;
    let nsc_limit = u32::try_from(origin + length).expect("secure-stage TCM is 32-bit");
    let code_end = code.base + code.block_size * u32::from(code.block_count);
    let mut regions = vec![(nsc_limit, code_end, false)];
    for bank in secure_stage::system_ram(database) {
        let base = u32::try_from(bank.origin).expect("system TCM is 32-bit");
        let length = u32::try_from(bank.length).expect("system TCM is 32-bit");
        regions.push((base, base + length, false));
    }
    if has_ocram {
        // Use the reachable OCRAM window from the core map. TRDC controls
        // access to its individual blocks and grants only the requested ones.
        let ocram = database
            .memory
            .regions
            .iter()
            .find(|region| region.name == "OCRAM")
            .ok_or_else(|| err("OCRAM", "no reachable OCRAM window in the chip database"))?;
        let base = ocram.base + crate::analysis::memory_alias(database, ocram.base, false);
        regions.push((base, base + ocram.length, false));
    }
    let rpmsg = ir.rpmsg.iter().find(|link| !link.remote_foreign);
    if let Some(link) = rpmsg {
        // `ddr_grants` opens the same windows in the TRDC. Attribute only the two
        // adjacent rings and the pool to non-secure firmware, leaving the
        // intervening vdev1 reservations untouched.
        let [tx, rx, pool] = link.bus.windows;
        regions.push((tx.base, rx.base + rx.length, false));
        regions.push((pool.base, pool.base + pool.length, false));
    }
    if regions.len() + 2 > 8 {
        return Err(err("RPMsg", "insufficient CM33 SAU regions"));
    }
    regions.push((0x4000_0000, 0x5000_0000, false));
    regions.push((
        nsc_limit - imx93_nsc_bytes(rpmsg.is_some()),
        nsc_limit,
        true,
    ));

    let mut result = Vec::new();
    // Disable the previous SAU configuration before replacing all eight slots.
    result.push([0xe000_edd0, 3, 0]);
    for index in 0..8 {
        result.push([0xe000_edd8, u32::MAX, index]);
        let rlar = if let Some(&(base, end, nsc)) = regions.get(index as usize) {
            result.push([0xe000_eddc, u32::MAX, base]);
            ((end - 1) & !31) | 1 | (u32::from(nsc) << 1)
        } else {
            0
        };
        result.push([0xe000_ede0, u32::MAX, rlar]);
    }
    result.push([0xe000_edd0, 3, 1]);
    Ok(result)
}

impl Pad {
    fn new(
        ir: &SystemIr,
        id: ResourceId,
        gpio: Option<(Op, [u32; 2], u32)>,
        sion: bool,
    ) -> Result<Self, CfgError> {
        let resource = &ir[id];
        let ResourceInfo::Pad {
            mux:
                Mux::Iomuxc {
                    mux_register,
                    mux_mode,
                    input,
                    config_register,
                },
            electrical,
        } = resource.info
        else {
            return Err(err_for(resource, "missing i.MX 93 IOMUXC route"));
        };
        let offset = |address: u32| {
            if (0x543c_0000..0x543c_1000).contains(&address) && address.is_multiple_of(4) {
                Ok(address - 0x543c_0000)
            } else {
                Err(err_for(
                    resource,
                    "IOMUXC register outside the secure window",
                ))
            }
        };
        let daisy = match input {
            Some((address, select)) => (offset(address)? << 16) | u32::from(select),
            None => 0,
        };
        let (ctl_mask, ctl) = pad_control(electrical);
        let (gpio, gpio_trdc, icns) = gpio.unwrap_or(([0; 3], [0; 2], 0));
        Ok(Self {
            mux_offset: offset(mux_register)?,
            mux: u32::from(mux_mode) | (u32::from(sion) << 4),
            daisy,
            ctl,
            ctl_offset: offset(config_register)?,
            ctl_mask,
            gpio,
            gpio_trdc,
            icns,
        })
    }
}

pub(crate) fn pad_control(config: PadConfig) -> (u32, u32) {
    // Match hal-imx9 pinctrl::speed and pad_bits. Vendor DSE overrides speed.
    let mut mask = 0;
    let mut value = 0;
    if let Some(bias) = config.bias {
        mask |= 0x600;
        value |= match bias {
            Bias::Disable => 0,
            Bias::PullUp => 0x200,
            Bias::PullDown => 0x400,
        };
    }
    if let Some(drive) = config.drive {
        mask |= 0x800;
        value |= u32::from(drive == Drive::OpenDrain) << 11;
    }
    let strength = config.speed.map(|speed| {
        let (slew, strength) = match speed {
            Speed::Low => (0, 1),
            Speed::Medium => (1, 2),
            Speed::High => (2, 4),
            Speed::VeryHigh => (3, 4),
        };
        mask |= 0x180;
        value |= slew << 7;
        strength
    });
    if let Some(strength) = config.vendor.dse.or(strength) {
        mask |= 0x7e;
        value |= ((1 << strength) - 1) << 1;
    }
    if let Some(schmitt) = config.schmitt {
        mask |= 0x1000;
        value |= u32::from(schmitt) << 12;
    }
    (mask, value)
}

impl Plan {
    pub(crate) fn expected_version(&self) -> u32 {
        use consortium_pmi_cmse::facts::{Clock, NO_ROOT, Pad, version};
        let clocks: Vec<_> = self
            .clocks
            .iter()
            .map(|&(lpcg, grant)| Clock {
                lpcg,
                root: self.roots.get(&lpcg).copied().unwrap_or(NO_ROOT),
                grant,
            })
            .collect();
        let pads: Vec<_> = self
            .pads
            .iter()
            .map(|pad| Pad {
                pad: pad.mux_offset,
                mux: pad.mux,
                daisy: pad.daisy,
                ctl: pad.ctl,
                ctl_offset: pad.ctl_offset,
                ctl_mask: pad.ctl_mask,
                gpio: pad.gpio,
                gpio_trdc: pad.gpio_trdc,
                icns: pad.icns,
            })
            .collect();
        version(
            self.breadcrumbs.unwrap_or(0),
            &[self.policy],
            &self.close,
            &self.grants,
            &self.sau,
            &self.core,
            &self.ocram,
            &clocks,
            &pads,
        )
    }

    pub(crate) fn render(&self) -> TokenStream {
        let breadcrumbs = self.breadcrumbs.map(|base| {
            let base = hex(base);
            quote! { breadcrumbs: #base, }
        });
        let policy = op_tokens(self.policy);
        let close = self.close.iter().copied().map(op_tokens);
        let grants = self.grants.iter().copied().map(op_tokens);
        let sau = self.sau.iter().copied().map(op_tokens);
        let core = self.core.iter().copied().map(op_tokens);
        let ocram = self.ocram.iter().copied().map(op_tokens);
        let clocks = self.clocks.iter().map(|&(key, op)| {
            let lpcg = hex(key);
            let grant = op_tokens(op);
            let root = self.roots.get(&key).map(|&root| {
                let root = hex(root);
                quote! { root: #root, }
            });
            quote! { { lpcg: #lpcg, #root grant: #grant } }
        });
        let pads = self.pads.iter().map(|pad| {
            let [key, mux, daisy, ctl, ctl_offset, ctl_mask] = [
                pad.mux_offset,
                pad.mux,
                pad.daisy,
                pad.ctl,
                pad.ctl_offset,
                pad.ctl_mask,
            ]
            .map(hex);
            let gpio = op_tokens(pad.gpio);
            let [word, mask] = pad.gpio_trdc.map(hex);
            let icns = (pad.icns != 0).then(|| {
                let icns = hex(pad.icns);
                quote! { , icns: #icns }
            });
            quote! { { pad: #key, mux: #mux, daisy: #daisy, ctl: #ctl,
            ctl_offset: #ctl_offset, ctl_mask: #ctl_mask, gpio: #gpio, gpio_trdc: [#word, #mask] #icns } }
        });
        quote! {
            #[allow(unused_macros)]
            macro_rules! __consortium_secure_stage {
                () => {
                    ::consortium_pmi_cmse::stage! {
                        #breadcrumbs
                        reset: [
                            policy: [#policy],
                            close: [#(#close),*],
                            grants: [#(#grants),*],
                            sau: [#(#sau),*],
                            core: [#(#core),*],
                            ocram: [#(#ocram),*],
                        ],
                        clocks: [#(#clocks),*],
                        pads: [#(#pads),*],
                    }
                };
            }
        }
    }
}

fn hex(value: u32) -> syn::LitInt {
    syn::LitInt::new(&format!("{value:#010x}"), Span::call_site())
}

fn op_tokens(op: Op) -> TokenStream {
    let [addr, clear, set] = op.map(hex);
    quote! { [#addr, #clear, #set] }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::{compile, diag::DiagCtxt, emit::rust};

    const MELT_POT: &str = include_str!("../../../../../examples/imx93/melt-pot/Consortium.toml");

    fn frozen(source: &str) -> crate::Frozen {
        let path = Path::new("Consortium.toml");
        crate::compile_with_diagnostics(source, path).unwrap()
    }

    #[test]
    fn dma4_channel_grant_covers_its_0x8000_page() {
        let source = format!("{MELT_POT}\n[peripheral.dma4_ch18]\nowner = \"cm33\"\n");
        let frozen = frozen(&source);
        let (_, stage) = frozen.analyses().unwrap().imx93_stage.as_ref().unwrap();
        // Management page 0x4200_0000 is block 0. Channel 18 at 0x420a_0000 is block 10.
        for grant in [[0x5247_0440, 8, 8], [0x5247_0444, 0x800, 0x800]] {
            assert!(
                stage.clocks.contains(&(0x8580, grant)),
                "{:x?}",
                stage.clocks
            );
        }
    }

    #[test]
    fn rpmsg_windows_replace_the_secure_dram_region() {
        const RPMSG: &str = include_str!("../../../../../examples/imx93/ipc-rpmsg/Consortium.toml");
        let frozen = frozen(RPMSG);
        let (_, stage) = frozen.analyses().unwrap().imx93_stage.as_ref().unwrap();
        // DID 2 regions 0 and 1 of the NICMIX MRC, both valid and non-secure.
        assert_eq!(
            stage.grants[stage.grants.len() - 4..],
            [
                [0x5902_8240, u32::MAX, 0xa400_0000],
                [0x5902_8244, u32::MAX, 0xa400_c011],
                [0x5902_8248, u32::MAX, 0xa402_0000],
                [0x5902_824c, u32::MAX, 0xa411_c011],
            ]
        );
    }

    #[test]
    fn imx93_grant_table_snapshot() {
        let source = format!(
            r#"{MELT_POT}

[[ipc.channel]]
name = "second"
doorbell = "mu2"
pattern = "memory"
primary = "cm33"
secondary = "linux"
party.linux = {{ chan = 0, type = "Command" }}
party.cm33 = {{ chan = 1, type = "SensorReading" }}
config.memory = {{ base = 0x0048c000, length = 0x4000 }}
mtu = 128

[peripheral.dma3_ch23]
owner = "cm33"

[peripheral.dma3_ch24]
owner = "cm33"

[peripheral.lpuart5]
owner = "cm33"
pin.rx = {{ pad = "GPIO_IO01", bias = "pull-up", speed = "high", schmitt = true, vendor.dse = 3 }}
clock = {{ expect = 24_000_000, check = false }}

[gpio.GPIO_IO00]
owner = "cm33"
mode = "input"
bias = "pull-down"
"#,
        );
        let frozen = frozen(&source);
        let analyses = frozen.analyses().unwrap();
        let (core, stage) = analyses.imx93_stage.as_ref().unwrap();

        assert_eq!(stage.breadcrumbs, Some(0x2048_4000));
        assert_eq!(stage.policy, [0x5428_0024, u32::MAX, 0x6644]);
        // Linux's view of the M33's ELE mailbox, then domains 3 and 10 of the secure RAM.
        assert_eq!(
            stage.close,
            [
                [0x5428_0780, 0x0008_0000, 0],
                [0x5428_2780, 8, 0],
                [0x5428_3580, 8, 0],
            ]
        );
        assert_eq!(stage.grants[1], [0x5428_0464, 15, 9]);
        // Exact masks exclude the Linux table and every failing P7 block.
        assert_eq!(
            stage.grants[2..],
            [
                [0x5428_2440, 0x8888_8800, 0x8888_8800],
                [0x5428_2444, 0x8888_8888, 0x8888_8888],
                [0x5428_2448, 0x8888_8888, 0x8888_8888],
                [0x5428_244c, 0x8888_8888, 0x8888_8888],
                [0x5428_2580, 0x8888_8000, 0x8888_8000],
                [0x5428_2584, 0x0888_8888, 0x0888_8888],
                [0x5428_2588, 0x8888_0000, 0x8888_0000],
                [0x5428_258c, 0x0008_8888, 0x0008_8888],
            ]
        );
        assert_eq!(
            stage.sau[4..10],
            [
                [0xe000_edd8, u32::MAX, 1],
                [0xe000_eddc, u32::MAX, 0x2000_3000],
                [0xe000_ede0, u32::MAX, 0x2000_efe1],
                [0xe000_edd8, u32::MAX, 2],
                [0xe000_eddc, u32::MAX, 0x2001_4000],
                [0xe000_ede0, u32::MAX, 0x2001_cfe1],
            ]
        );
        assert_eq!(stage.grants[0], [0x5428_0460, 0x00f0_0000, 0x0090_0000]);
        assert_eq!(
            stage.ocram,
            [[0x5902_6440, 0x8088, 0x8088], [0x5902_6580, 0x8088, 0x8088]]
        );
        assert!(
            stage
                .clocks
                .contains(&(0x84c0, [0x5428_0450, 0x0800, 0x0800]))
        );
        assert!(
            stage
                .clocks
                .contains(&(0x84c0, [0x5247_0460, 0x8000, 0x8000]))
        );
        assert!(stage.clocks.contains(&(0x8540, [0x5428_044c, 0x88, 0x88])));
        assert!(stage.clocks.contains(&(0x88c0, [0x5247_0580, 8, 8])));
        // LPIT1 (LPCG 0x8a00) runs from bus_aon_root, CCM root 6.
        assert_eq!(stage.roots.get(&0x8a00), Some(&(6 * 0x80)));
        assert!(stage.core.iter().any(|&[addr, _, set]| {
            addr == NVIC_ITNS
                && set & ((1 << 15) | (1 << 21) | (1 << 23)) == (1 << 15) | (1 << 21) | (1 << 23)
        }));
        assert_eq!(stage.pads[0].gpio, [0x5381_0010, 1, 1]);
        assert_eq!(stage.pads[1].daisy, 0x0430_0001);
        assert_eq!(stage.pads[1].ctl, 0x130e);

        // `stage!` builds the services' gate and row tables in const context and
        // refuses (at compile time) rows that are not adjacent per key or that
        // touch more than NSE bits. Run the same builders on this table.
        let clocks: Vec<_> = stage
            .clocks
            .iter()
            .map(|&(lpcg, grant)| consortium_pmi_cmse::facts::Clock {
                lpcg,
                root: stage
                    .roots
                    .get(&lpcg)
                    .copied()
                    .unwrap_or(consortium_pmi_cmse::facts::NO_ROOT),
                grant,
            })
            .collect();
        assert!(consortium_pmi_cmse::__stage::gate_count(&clocks) > 0);
        for clock in &clocks {
            let _ = consortium_pmi_cmse::__stage::rows::<1>(std::slice::from_ref(clock));
        }

        let rendered = crate::render(stage.render()).unwrap();
        let mut settings = insta::Settings::clone_current();
        settings.set_snapshot_path(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots"));
        settings.bind(|| insta::assert_snapshot!("imx93_secure_stage", rendered));

        let ty_crate = syn::parse_str("::shared").unwrap();
        let cm33 = crate::render(rust::initialize(analyses, *core, &ty_crate)).unwrap();
        let ap = crate::render(rust::initialize(analyses, VisibleCore::Ap, &ty_crate)).unwrap();
        assert!(cm33.contains(&rendered));
        assert!(!ap.contains("__consortium_secure_stage"));
    }

    /// The services match a pad claim word for word, so the non-secure
    /// applier's encoding of the settings `init()` passes must equal the entry
    /// this module writes for the same manifest pad.
    #[test]
    fn pad_entries_match_the_cmse_applier() {
        use consortium_hal_imx9::hal::pinctrl::{Mux as HalMux, PinConfig};

        // `emit::rust::assignment::pad_config`, with hal-imx9's i.MX 93 speed table.
        fn pin_configs(config: PadConfig) -> Vec<PinConfig> {
            let mut out = Vec::new();
            out.extend(config.bias.map(|bias| match bias {
                Bias::Disable => PinConfig::BiasDisable,
                Bias::PullUp => PinConfig::PullUp,
                Bias::PullDown => PinConfig::PullDown,
            }));
            out.extend(config.drive.map(|drive| match drive {
                Drive::OpenDrain => PinConfig::OpenDrain,
                Drive::PushPull => PinConfig::PushPull,
            }));
            if let Some(speed) = config.speed {
                let (slew, strength) = match speed {
                    Speed::Low => (0, 1),
                    Speed::Medium => (1, 2),
                    Speed::High => (2, 4),
                    Speed::VeryHigh => (3, 4),
                };
                out.extend([
                    PinConfig::SlewRate(slew),
                    PinConfig::DriveStrength(strength),
                ]);
            }
            out.extend(config.schmitt.map(PinConfig::InputSchmitt));
            out.extend(
                config
                    .vendor
                    .dse
                    .map(|dse| PinConfig::DriveStrength(dse.into())),
            );
            out
        }

        let route = HalMux::Iomuxc {
            mux: 0x98,
            mode: 2,
            input: Some((0x3cc, 1)),
            config: 0x248,
            sion: false,
        };
        let biases = [
            None,
            Some(Bias::Disable),
            Some(Bias::PullUp),
            Some(Bias::PullDown),
        ];
        let drives = [None, Some(Drive::PushPull), Some(Drive::OpenDrain)];
        let speeds = [
            None,
            Some(Speed::Low),
            Some(Speed::Medium),
            Some(Speed::High),
            Some(Speed::VeryHigh),
        ];
        for bias in biases {
            for drive in drives {
                for speed in speeds {
                    for schmitt in [None, Some(false), Some(true)] {
                        for dse in [None, Some(1), Some(6)] {
                            let mut config = PadConfig {
                                bias,
                                drive,
                                speed,
                                schmitt,
                                ..Default::default()
                            };
                            config.vendor.dse = dse;
                            let (mask, value) = pad_control(config);
                            let words =
                                consortium_pmi_cmse::encode_pad(route, &pin_configs(config))
                                    .unwrap();
                            assert_eq!(words[3], mask << 16 | value, "{config:?}");
                        }
                    }
                }
            }
        }

        // The route words, for every pad of a manifest with a GPIO (SION) and a
        // peripheral input.
        let source = format!(
            "{MELT_POT}\n[peripheral.lpuart5]\nowner = \"cm33\"\n\
             pin.rx = {{ pad = \"GPIO_IO01\", bias = \"pull-up\" }}\n\
             clock = {{ expect = 24_000_000, check = false }}\n\
             [gpio.GPIO_IO00]\nowner = \"cm33\"\nmode = \"input\"\n"
        );
        let frozen = frozen(&source);
        let (_, stage) = frozen.analyses().unwrap().imx93_stage.as_ref().unwrap();
        let ir = frozen.ir();
        assert!(!stage.pads.is_empty());
        for pad in &stage.pads {
            let resource = ir
                .resources()
                .iter()
                .find(|resource| {
                    matches!(resource.info, ResourceInfo::Pad {
                        mux: Mux::Iomuxc { mux_register, .. }, ..
                    } if mux_register == 0x543c_0000 + pad.mux_offset)
                })
                .unwrap();
            let ResourceInfo::Pad {
                mux:
                    Mux::Iomuxc {
                        mux_mode,
                        input,
                        config_register,
                        ..
                    },
                electrical,
            } = resource.info
            else {
                unreachable!()
            };
            let route = HalMux::Iomuxc {
                mux: pad.mux_offset as u16,
                mode: mux_mode,
                input: input.map(|(address, select)| ((address - 0x543c_0000) as u16, select)),
                config: (config_register - 0x543c_0000) as u16,
                sion: pad.mux & 0x10 != 0,
            };
            let words = consortium_pmi_cmse::encode_pad(route, &pin_configs(electrical)).unwrap();
            assert_eq!(
                words,
                [
                    pad.mux_offset,
                    pad.mux,
                    pad.daisy,
                    pad.ctl_mask << 16 | pad.ctl
                ],
                "{}",
                resource.key
            );
        }
    }

    #[test]
    fn no_stage_when_opted_out_or_no_cm33_endpoint() {
        let opted_out = format!("{MELT_POT}\n[remoteproc.cm33]\nsecure_stage = false\n");
        assert!(frozen(&opted_out).analyses().unwrap().imx93_stage.is_none());

        let source = "[profile]\nchip = \"mimx9352\"\nshared = \"./shared\"\ndeploy_root = \"/opt/consortium\"\n";
        assert!(frozen(source).analyses().unwrap().imx93_stage.is_none());
    }

    #[test]
    fn stage_without_ipc_or_debug_omits_ocram_grants_and_breadcrumbs() {
        let source = r#"
[profile]
chip = "mimx9352"
shared = "./shared"
deploy_root = "/opt/consortium"

[endpoints]
cm33 = "./mcu"
"#;
        let frozen = frozen(source);
        let (_, stage) = frozen.analyses().unwrap().imx93_stage.as_ref().unwrap();
        assert_eq!(stage.breadcrumbs, None);
        assert!(stage.ocram.is_empty());
        assert_eq!(
            stage.clocks,
            [(0x8a00, [0x5428_0454, 0x8000_0000, 0x8000_0000])]
        );
    }

    /// The executor's line reaches non-secure firmware, and is not routed without it.
    #[test]
    fn executor_line_is_routed_non_secure() {
        let itns_bit = |source: &str| {
            let frozen = frozen(source);
            let (core, stage) = frozen.analyses().unwrap().imx93_stage.as_ref().unwrap();
            let map = frozen.ir().target().chipmap(*core).unwrap().unwrap();
            let irq = map.irq("LPSPI8").unwrap().number;
            let word = NVIC_ITNS + 4 * u32::from(irq / 32);
            let [_, _, set] = stage
                .core
                .iter()
                .copied()
                .find(|&[addr, _, _]| addr == word)
                .expect("every implemented ITNS word is written");
            set & (1 << (irq % 32)) != 0
        };
        assert!(!itns_bit(MELT_POT));
        let with_executor = format!(
            "{MELT_POT}\n[executor.fast]\ncore = \"cm33\"\ninterrupt = \"LPSPI8\"\npriority = 0x40\n"
        );
        assert!(itns_bit(&with_executor));
    }

    #[test]
    fn plan_rejects_peripheral_without_an_lpcg() {
        let source = format!("{MELT_POT}\n[peripheral.lpcac_pc]\nowner = \"cm33\"\n");
        let frozen = compile(
            &source,
            Path::new("Consortium.toml"),
            &mut DiagCtxt::default(),
        )
        .unwrap();
        let err = frozen.analyses().unwrap_err();
        assert_eq!(err.code().as_str(), "CFG0705");
        assert!(
            err.to_string()
                .contains("LPCAC_PC (peripheral.lpcac_pc.owner): no LPCG key"),
            "{err}"
        );
    }
}
