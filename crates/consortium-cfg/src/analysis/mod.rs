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

//! Computes the hardware layout used by Rust, Linux, and the builder.

use std::collections::HashMap;

use consortium_data::config::pin::Edge;
use consortium_data::config::{GpioMode, Initial, Party, VisibleCore};
use consortium_data::database::{ChipDatabase, HardwareDoorbellPeripheral, MemoryRegionType};
use consortium_data::signal::Mux;

use crate::emit::rust::address::{Address, ApAddress};
use crate::emit::rust::assignment::{
    Device, DeviceKind, DriverAssignment, GpioAssignment, Pad, Select,
};
use crate::emit::rust::debug::{DebugLogs, DebugRing, ElfLocation, RpmsgLog};
use crate::emit::rust::interrupt::InterruptLine;
use crate::emit::rust::ipc::{Channel, DoorbellMeta, DoorbellRingerSide, ShmNode, Transceiver};
use crate::emit::rust::peripheral::{
    PeripheralHandler, PeripheralInstance, PeripheralInterrupt, Peripherals,
};
use crate::emit::rust::region::Region;
use crate::emit::rust::time::TimeBase;
use uio_layout::SharedWindow;
use uio_layout::ToUio;
use vector_table::{BellA, HardwareDoorbell};

use crate::{
    Frozen,
    error::CfgError,
    ir::{self, Function, Owner, ResourceId, ResourceInfo, ResourceKey, SystemIr, WindowSide},
    target::{Family, Target},
};

pub(crate) mod clocks;
pub mod core_setup;
pub mod memory_layout;
pub mod scmi;
mod uio_layout;
pub mod vector_table;

pub use core_setup::CoreSetup;
pub use memory_layout::MemoryLayout;
pub use uio_layout::{UioBacking, UioClock, UioDevice, UioLayout};
pub use vector_table::VectorTable;

/// The shared analyses for one frozen configuration.
#[derive(Debug)]
pub struct Analyses {
    pub linux: LinuxLayout,
    pub cores: CoreSetup,
    pub vectors: VectorTable,
    pub(crate) imx93_stage: Option<(VisibleCore, crate::emit::platform::imx93::Plan)>,
    pub(crate) imx93_clocks: clocks::CcmChecks,
    pub(crate) clocks: HashMap<VisibleCore, clocks::ClockSetup>,
    /// The SCMI agent each controller core's `init()` builds (SUP-C3.1).
    pub(crate) scmi: HashMap<VisibleCore, scmi::ScmiAgent>,
    /// The clocks each SCMI agent reads into the rate snapshot (SUP-C3.3).
    pub(crate) scmi_clocks: HashMap<VisibleCore, clocks::ScmiClocks>,
}

/// Physical layout shared by the Linux emitter and the build pipeline.
#[derive(Debug, Clone, Default)]
pub struct LinuxLayout {
    pub(crate) rpmsg: Vec<ir::RpmsgChannel>,
    pub uio: UioLayout,
    pub memory: MemoryLayout,
    pub(crate) ownership: crate::emit::linux::ownership::Ownership,
    pub(crate) hse_override: Option<(u32, consortium_data::config::OscillatorMode)>,
}

/// The chip HAL crate the generated peripheral handles are typed against,
/// selected by chip family: STM32MP2 uses `consortium-hal-stm32mp2`, and the
/// i.MX 9 families use `consortium-hal-imx9`.
fn hal_crate_path(chip: &str) -> String {
    if chip.to_ascii_lowercase().starts_with("stm32") {
        "::consortium_hal_stm32mp2".to_string()
    } else {
        "::consortium_hal_imx9".to_string()
    }
}

pub(crate) fn compute(frozen: &Frozen) -> Result<Analyses, CfgError> {
    let ir = frozen.ir();
    let target = ir.target();
    let database = &target.database;
    let mut transceivers = Vec::new();
    let mut regions: Vec<SharedWindow> = Vec::new();

    // Doorbells in first-appearance order. This only fixes a provisional
    // `uioN` layout; the whole device list is re-sorted into memory order
    // after assembly below, which rewrites every recorded id.
    let mut doorbell_order: Vec<String> = Vec::new();
    let mut bells: Vec<HardwareDoorbell> = Vec::new();

    let mut channels: Vec<_> = ir
        .functions()
        .iter()
        .filter_map(|function| match function {
            Function::IpcChannel(channel) => Some(channel),
            _ => None,
        })
        .collect();
    channels.sort_by_key(|channel| channel.declaration);
    for channel in channels {
        consortium_core::log::trace!("lowering ipc channel '{}'", channel.name);
        let [primary, secondary] = &channel.endpoints;
        let primary_party = primary.party;
        let secondary_party = secondary.party;
        let primary_core = primary_party.core();
        let secondary_core = secondary_party.core();
        let db_doorbell = ir.doorbell(primary.window);
        let meta = DoorbellMeta {
            r#type: db_doorbell.r#type,
            id: channel.instance,
        };
        let memory = ir.memory(channel.memory);
        let primary_window = bank(&ir[primary.window].key, DoorbellRingerSide::Primary);
        let secondary_window = bank(&ir[secondary.window].key, DoorbellRingerSide::Secondary);
        // Region lives in `uio0`; its mmap slot is its declaration order.
        let region_mmap = regions.len();
        regions.push(SharedWindow {
            memory,
            cache: channel.cached,
        });

        // Reserve / reuse this doorbell's provisional `uioN` device (offset
        // by 1 for the shared-memory device at pre-sort `uio0`).
        let doorbell_key = db_doorbell.name.to_ascii_lowercase();
        let doorbell_uio = match doorbell_order.iter().position(|n| *n == doorbell_key) {
            Some(index) => index + 1,
            None => {
                doorbell_order.push(doorbell_key.clone());
                doorbell_order.len()
            }
        };

        // The AP resolves addresses through UIO; controller cores embed the
        // physical base. Each base is the chip's canonical offset; the real
        // address adds the security-domain alias for the accessing party
        // (e.g. STM32MP2 maps peripherals non-secure at 0x4000_0000 and
        // secure at 0x5000_0000). Record both participants that are
        // controllers, aliased to that party's world.
        let region_cp = controller_bases([primary_party, secondary_party], memory.base, |secure| {
            memory_alias(database, memory.base, secure)
        });
        let doorbell_cp =
            controller_doorbell_bases(db_doorbell, [primary_party, secondary_party], |secure| {
                peripheral_alias(database, secure)
            });

        let region_address = Address {
            ap: ApAddress {
                uio_id: 0,
                mmap_id: region_mmap,
            },
            cp: region_cp,
        };
        let doorbell_address = Address {
            ap: ApAddress {
                uio_id: doorbell_uio,
                mmap_id: 0,
            },
            cp: doorbell_cp,
        };

        let channel_primary = Channel {
            doorbell_chan: ir.line(primary.data) as u8,
            ack_chan: primary.ack.map(|id| ir.line(id) as u8),
            type_name: primary.message.clone(),
            buffer_name: format!("{}_tx_buf", channel.name),
        };
        let channel_secondary = Channel {
            doorbell_chan: ir.line(secondary.data) as u8,
            ack_chan: secondary.ack.map(|id| ir.line(id) as u8),
            type_name: secondary.message.clone(),
            buffer_name: format!("{}_rx_buf", channel.name),
        };

        // Record this doorbell's used channels and the IRQ of each
        // participating party (keyed by core) for NVIC enablement. Only the
        // parties on this channel are recorded, so the secure/non-secure
        // IRQ variant is the one this channel actually uses.
        record_bell(
            &mut bells,
            &doorbell_key,
            &doorbell_address,
            meta,
            [
                (
                    primary_core,
                    party_irq(db_doorbell, primary_party),
                    ir.line(primary.data) as u8,
                    primary_window,
                ),
                (
                    secondary_core,
                    party_irq(db_doorbell, secondary_party),
                    ir.line(secondary.data) as u8,
                    secondary_window,
                ),
            ],
        );

        transceivers.push(Transceiver {
            name: channel.name.clone(),
            doorbell_address,
            mtu: channel.mtu,
            codec: channel.codec,
            region: Region {
                r#type: memory_type(database, memory.base),
                cache: channel.cached,
                address: region_address,
                length: memory.length,
            },
            channel_primary: (primary_core, channel_primary),
            channel_secondary: (secondary_core, channel_secondary),
            doorbell: meta,
            doorbell_window: (primary_window, secondary_window),
        });
    }

    // Assemble the UIO device list in a provisional order: shared memory
    // first, then each doorbell. Linux is non-secure, so every mapped window
    // is offset by the non-secure alias. The final `uioN` ids are fixed by
    // the memory-order sort after the dbg device is appended.
    let mut uio = Vec::new();
    consortium_core::log::trace!("lowering {} shared-memory regions to UIO", regions.len());
    if let Some(mut device) = regions.as_slice().to_uio()? {
        for window in &mut device.mmap {
            window.0 += memory_alias(database, window.0, false);
        }
        uio.push(("ipc-shm".to_string(), device));
    }
    let doorbell_alias = peripheral_alias(database, false);
    for name in &doorbell_order {
        consortium_core::log::trace!("lowering doorbell '{}' to UIO", name);
        let db_doorbell = target.doorbell(name).ok_or_else(|| {
            consortium_core::log::trace!("unknown doorbell '{}' during UIO assembly", name);
            CfgError::Manifest(format!("unknown doorbell '{name}'"))
        })?;
        if let Some(mut device) = db_doorbell.to_uio()? {
            for window in &mut device.mmap {
                window.0 += doorbell_alias;
            }
            // The interrupt-parent (GIC) label is a chip-level property; the
            // STM32MP2 root sets no default, so a root-level doorbell node
            // needs it explicit or its IRQ never binds.
            device.interrupt_parent = Some(database.interrupt_parent.clone());
            uio.push((name.clone(), device));
        }
    }

    // Debug log rings carry no security world (the table is keyed by a bare
    // core), so each logger embeds its ring through the non-secure SRAM
    // alias, matching both the firmware's own view of memory and Linux's
    // (Linux is non-secure too, so the AP maps the same physical address).

    // The AP maps every dbg ring through one aggregate `dbg-shm` UIO device,
    // appended after the IPC/doorbell devices. Sort by core name so the mmap
    // window order is deterministic and agrees with the host codegen, which
    // sorts the same way.
    let dbg_uio_id = uio.len();
    let dbg_cores = ir.functions().iter().filter_map(|function| match function {
        Function::DebugRing { core, memory, mtu } => Some((*core, ir.memory(*memory), *mtu)),
        _ => None,
    });
    let mut dbg_windows = Vec::new();
    let mut dbg_rings = HashMap::new();
    for (mmap_id, (core, memory, mtu)) in dbg_cores.enumerate() {
        let dbg_alias = memory_alias(database, memory.base, false);
        let base = u64::from(memory.base) + u64::from(dbg_alias);
        dbg_windows.push((base as u32, memory.length));
        dbg_rings.insert(
            core,
            DebugRing {
                base,
                length: u64::from(memory.length),
                mtu,
                ap_uio_id: dbg_uio_id,
                ap_mmap_id: mmap_id,
                elf: ElfLocation::verbatim(
                    endpoint_artifact(frozen.manifest(), core).unwrap_or_default(),
                ),
            },
        );
    }
    if !dbg_windows.is_empty() {
        uio.push((
            "dbg-shm".to_string(),
            UioDevice {
                mmap: dbg_windows,
                irq: None,
                backing: UioBacking::ReservedMemory,
                dma_coherent: Vec::new(),
                interrupt_parent: None,
                clock: None,
            },
        ));
    }

    // Order every UIO device — shared memory, doorbells, and the aggregate
    // dbg-ring device alike — by ascending mapped base, so the `uioN` ids
    // follow the memory map the kernel enumerates rather than the assembly
    // order above. The provisional ids recorded in the transceiver/doorbell
    // addresses and dbg rings are then rewritten to their sorted positions.
    let device_base =
        |device: &UioDevice| device.mmap.iter().map(|(base, _)| *base).min().unwrap_or(0);
    let mut remap = vec![0usize; uio.len()];
    let old_index: HashMap<String, usize> = uio
        .iter()
        .enumerate()
        .map(|(id, (name, _))| (name.clone(), id))
        .collect();
    uio.sort_by_key(|(_, device)| device_base(device));
    for (new_id, (name, _)) in uio.iter().enumerate() {
        remap[old_index[name]] = new_id;
    }
    for transceiver in &mut transceivers {
        transceiver.region.address.ap.uio_id = remap[transceiver.region.address.ap.uio_id];
        transceiver.doorbell_address.ap.uio_id = remap[transceiver.doorbell_address.ap.uio_id];
    }
    for bell in &mut bells {
        bell.address.ap.uio_id = remap[bell.address.ap.uio_id];
    }
    for ring in dbg_rings.values_mut() {
        ring.ap_uio_id = remap[ring.ap_uio_id];
    }

    // The doorbell database records only a raw NVIC position, so recover
    // each controller-core line's name from that core's chip map — the same
    // dump the PAC's `Interrupt` enum is generated from, making the name the
    // variant generated bring-up should spell. A core the PAC's shipped
    // table does not describe (`has_pac_interrupts`) keeps the raw number,
    // because there the variant of that name carries another core's line.
    // An SCMI agent completed by its doorbell needs that line's vector and
    // NVIC enable exactly as an IPC doorbell does. Its window is reserved for
    // the agent (CFG0702), so it never merges with an IPC bell.
    let scmi = scmi::agents(ir);
    let mut agents: Vec<_> = scmi.iter().collect();
    agents.sort_by_key(|(core, _)| core.to_string());
    bells.extend(
        agents
            .into_iter()
            .filter_map(|(core, agent)| agent.bell(*core)),
    );
    // RPMsg consumes only the controller window. Linux keeps its mailbox driver.
    for link in ir.rpmsg.iter().filter(|link| !link.remote_foreign) {
        let key = &link.bus.doorbell;
        let db = target.doorbell(key).expect("validated RPMsg mailbox");
        let party = db
            .parties
            .iter()
            .find(|p| p.core.core() == link.core && !party_secure(p.core))
            .expect("validated RPMsg party");
        // The window's own entry carries its base and interrupt, whichever core
        // the party table lists there.
        let window = match link.bus.window {
            Some(window) => db
                .parties
                .iter()
                .find(|p| p.window == window && !party_secure(p.core))
                .expect("validated RPMsg window"),
            None => party,
        };
        let address = Address {
            ap: ApAddress {
                uio_id: 0,
                mmap_id: 0,
            },
            cp: HashMap::from([(link.core, window.memory + peripheral_alias(database, false))]),
        };
        record_bell(
            &mut bells,
            key,
            &address,
            key.parse()?,
            link.bus
                .lines
                .map(|line| (link.core, Some(window.irq), line, link.controller_side())),
        );
    }
    let mut bella = BellA { bells };
    bella.resolve_variants(|core, number| {
        let map = target.chipmap(core).ok().flatten()?;
        if !map.has_pac_interrupts() {
            return None;
        }
        map.irq_by_number(number).map(|entry| entry.name.clone())
    });
    let peripherals = lower_peripherals(ir)?;
    consortium_core::log::trace!(
        "lowering complete: {} transceivers, {} uio devices, {} peripheral instances",
        transceivers.len(),
        uio.len(),
        peripherals.instances.len()
    );
    let core_peripherals = lower_core_peripherals(target, &transceivers, &peripherals);
    let ipc = ShmNode::new(transceivers);
    let mut core_setup = core_setup::controllers(&ipc);
    let mut wired: Vec<_> = ir
        .functions()
        .iter()
        .filter_map(|f| match f {
            Function::Wired { link, .. } => Some((**link).clone()),
            _ => None,
        })
        .collect();
    for link in &mut wired {
        let resolve = |key: &str| {
            peripherals
                .instances
                .iter()
                .find(|p| p.key == key && p.interrupts.iter().any(|irq| irq.line.variant.is_some()))
                .ok_or_else(|| {
                    CfgError::Manifest(format!("wired peripheral {key} needs an interrupt binding"))
                })
        };
        let port = resolve(&link.peripheral)?;
        link.peripheral = port.singleton.clone();
        if let consortium_data::config::ipc::WiredConfig::Uart { dma: Some(dma), .. } =
            &mut link.config
        {
            dma.channel = resolve(&dma.channel)?.singleton.clone();
            let window = &mut dma.memory;
            window.base += memory_alias(database, window.base, false);
            let setup = core_setup.entry(port.owner).or_default();
            if setup.uncached.len() >= 8 {
                return Err(CfgError::Manifest("UART DMA exceeds the MPU layout".into()));
            }
            setup.uncached.push((window.base, window.length));
        }
    }
    for (core, layout) in ir.remoteproc.iter().filter(|(_, l)| l.rpmsg) {
        let link = ir
            .rpmsg
            .iter()
            .find(|c| c.core == *core)
            .expect("resolved RPMsg bus");
        if link.remote_foreign || core.to_string() == "cm0p" {
            continue;
        }
        let setup = core_setup.entry(*core).or_default();
        core_setup::rpmsg_mpu(setup, *core, layout.shmem.window, link.bus.windows)?;
    }
    let hse_override = if target.family == crate::target::Family::Stm32mp2 {
        ir.resource_id(&crate::ir::ResourceKey::Clock("hse".into()))
            .and_then(|id| ir.clock(id))
            .and_then(
                |clock| match (clock.declaration.as_ref(), &clock.setting, clock.rate) {
                    (
                        Some(_),
                        crate::ir::ClockSetting::Oscillator(Some(mode)),
                        crate::ir::Rate::Fixed(hz),
                    ) => Some((hz, *mode)),
                    _ => None,
                },
            )
    } else {
        None
    };
    let vectors = VectorTable { doorbells: bella };
    let executors = executors(frozen)?;
    let imx93_stage = crate::emit::platform::imx93::plan(ir, &vectors, &executors)?;
    Ok(Analyses {
        imx93_stage,
        imx93_clocks: clocks::imx93(ir),
        clocks: clocks::stm32(ir),
        scmi_clocks: scmi
            .keys()
            .map(|&core| (core, clocks::imx95(ir, core)))
            .collect(),
        scmi,
        linux: LinuxLayout {
            rpmsg: ir.rpmsg.clone(),
            ownership: crate::emit::linux::ownership::Ownership::from_ir(ir)?,
            hse_override,
            uio: UioLayout { devices: uio },
            memory: MemoryLayout {
                remoteproc: ir.remoteproc.clone(),
            },
        },
        cores: CoreSetup {
            wired,
            ipc,
            debug: DebugLogs::new(dbg_rings, ir.debug_mode).with_rpmsg(ir.rpmsg.iter().filter_map(
                |link| {
                    let (address, mtu) = link.debug?;
                    let elf = ElfLocation::verbatim(
                        endpoint_artifact(frozen.manifest(), link.core).unwrap_or_default(),
                    );
                    Some((
                        link.core,
                        RpmsgLog {
                            index: link.index,
                            address,
                            mtu,
                            elf,
                        },
                    ))
                },
            )),
            peripherals,
            core_peripherals,
            controllers: core_setup,
            time_drivers: ir
                .functions()
                .iter()
                .filter_map(|function| match function {
                    Function::TimeDriver {
                        core, timer: None, ..
                    } => Some((*core, TimeBase::SysTick)),
                    Function::TimeDriver {
                        core,
                        timer: Some(timer),
                        ..
                    } => match &ir[*timer].info {
                        ResourceInfo::Peripheral { singleton } => {
                            Some((*core, TimeBase::Timer(singleton.clone())))
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .collect(),
            executors,
        },
        vectors,
    })
}

/// Each core's `[executor.*]` entries with the PAC variant of their line, as
/// `resolve::executor` checked them.
fn executors(
    frozen: &Frozen,
) -> Result<HashMap<VisibleCore, Vec<crate::emit::rust::executor::Executor>>, CfgError> {
    let target = frozen.ir().target();
    let mut by_core = HashMap::<_, Vec<_>>::new();
    for (name, executor) in &frozen.manifest().executor {
        let Some(irq) = target
            .chipmap(executor.core)?
            .and_then(|map| map.irq(&executor.interrupt))
        else {
            continue;
        };
        by_core
            .entry(executor.core)
            .or_default()
            .push(crate::emit::rust::executor::Executor {
                name: name.clone(),
                interrupt: irq.name.clone(),
                priority: executor.priority,
            });
    }
    Ok(by_core)
}

/// The peripheral instance names each controller core's bundled chip map
/// lists, which is exactly the set code generation may name as a HAL
/// peripheral singleton. Cores with no bundled map get no entry, and their
/// generated code keeps the address-based construction.
fn lower_core_peripherals(
    target: &Target,
    transceivers: &[Transceiver],
    peripherals: &Peripherals,
) -> HashMap<VisibleCore, Vec<String>> {
    // Every controller core code generation runs for: a party to some
    // transceiver, or the owner of some peripheral.
    let mut cores: Vec<VisibleCore> = transceivers
        .iter()
        .flat_map(|t| [t.channel_primary.0, t.channel_secondary.0])
        .chain(peripherals.instances.iter().map(|p| p.owner))
        .chain(peripherals.gpios.iter().map(|gpio| gpio.owner))
        .filter(|core| matches!(core, VisibleCore::Mcore(_)))
        .collect();
    cores.sort_by_key(|core| core.to_string());
    cores.dedup();

    cores
        .into_iter()
        .filter_map(|core| {
            let map = target.chipmap(core).ok().flatten()?;
            Some((core, map.peripheral_names()))
        })
        .collect()
}

/// Resolves the `[peripheral.<name>]` entries owned by controller cores into
/// the [`Peripherals`] IR, using the per-core chip map for bases and
/// interrupt numbers.
///
/// The HAL owns driver construction. Lowering supplies singletons, async
/// bindings, and the manifest rates used by I2C.
fn lower_peripherals(ir: &SystemIr) -> Result<Peripherals, CfgError> {
    let target = ir.target();
    let mut instances = Vec::new();
    let mut gpios = Vec::new();
    let mut names = HashMap::new();

    for function in ir.functions() {
        let peripheral = match function {
            Function::Driver(peripheral) => peripheral,
            Function::Gpio(gpio) => {
                let Owner::Core(owner @ VisibleCore::Mcore(_)) = ir[gpio.pin].grants[0].owner
                else {
                    continue;
                };
                let pad = gpio_pad(ir, gpio.pin)?;
                let site = format!("gpio.{}", pad.name);
                let interrupt = gpio
                    .interrupt
                    .map(|edge| gpio_interrupt(ir, gpio.pin, owner, &pad, edge, &site))
                    .transpose()?;
                let default_mode = if interrupt.is_some() {
                    GpioMode::Input
                } else {
                    GpioMode::Flex
                };
                let mode = gpio.mode.unwrap_or(default_mode);
                if mode == GpioMode::Analog && target.family != Family::Stm32mp2 {
                    return Err(CfgError::GpioRule(format!(
                        "{site}: analog mode is unavailable on this chip"
                    )));
                }
                claim_field(&mut names, owner, gpio.name.to_ascii_uppercase(), &site)?;
                gpios.push(GpioAssignment {
                    owner,
                    name: gpio.name.clone(),
                    pad,
                    mode,
                    active: gpio.active,
                    initial: gpio.initial.unwrap_or(Initial::Inactive),
                    interrupt,
                });
                continue;
            }
            _ => continue,
        };
        let Owner::Core(owner @ VisibleCore::Mcore(_)) = ir[peripheral.instance].grants[0].owner
        else {
            continue;
        };
        let name = &peripheral.name;
        let core = owner.to_string();
        let Some(map) = target.chipmap(owner)? else {
            continue;
        };
        let (singleton, module, interrupts) = if let Some(channel) = map.edma_channel(name) {
            let mut interrupts = Vec::new();
            if let Some(irq) = channel.completion {
                interrupts.push(driver_interrupt(map, irq, PeripheralHandler::Driver("dma")));
            }
            if let Some(irq) = channel.error {
                interrupts.push(driver_interrupt(
                    map,
                    irq,
                    PeripheralHandler::DmaError(channel.controller.to_string()),
                ));
            }
            (channel.name, Some("dma"), interrupts)
        } else if let Some(entry) = map.peripheral(name) {
            (
                entry.name.clone(),
                driver_module(entry.kind()),
                peripheral_interrupts(map, entry),
            )
        } else {
            consortium_core::log::trace!(
                "peripheral '{}' absent from chip map for '{}'",
                name,
                core
            );
            continue;
        };

        let site = format!("peripheral.{name}");
        claim_field(&mut names, owner, singleton.clone(), &site)?;
        let mut pins = Vec::new();
        for (signal, pad) in &peripheral.pins {
            if matches!(
                ir[*pad].info,
                ResourceInfo::Pad {
                    mux: Mux::Dedicated,
                    ..
                }
            ) {
                continue;
            }
            pins.push((signal.clone(), peripheral_pad(ir, *pad)?));
        }
        let mut devices = Vec::new();
        for device in &peripheral.devices {
            let site = format!("{site}.device.{}", device.name);
            claim_field(
                &mut names,
                owner,
                format!("{singleton}_{}", device.name.to_ascii_uppercase()),
                &site,
            )?;
            devices.push(lower_device(ir, device)?);
        }
        let clock = peripheral.clock.and_then(|id| ir.clock(id));
        let clock_hz = clock.and_then(|clock| {
            clock
                .rate
                .hertz()
                .or_else(|| clock.expectations.first().map(|expected| expected.rate))
        });
        if target.family != Family::Stm32mp2
            && matches!(
                module,
                Some("can" | "i2c" | "i3c" | "spi" | "timer" | "uart")
            )
            && clock_hz.is_none()
            && !(target.family == Family::Imx93
                && map
                    .peripheral(name)
                    .is_some_and(|entry| entry.clock_root.is_some()))
            // i.MX 95/952: the SCMI snapshot reads the instance's root at boot.
            && !(target.family == Family::Imx95
                && map.peripheral(name).is_some_and(|entry| {
                    matches!(
                        entry.clock,
                        Some(consortium_data::chipmap::ClockGate::Scmi { .. })
                    )
                }))
        {
            return Err(CfgError::Manifest(format!(
                "{site}: supply the board's functional clock rate for this controller driver"
            )));
        }
        let watchdog_ticks = if module == Some("watchdog") {
            Some(watchdog_ticks(
                target.family,
                peripheral.hw.timeout,
                clock_hz,
                &site,
            )?)
        } else {
            None
        };

        instances.push(PeripheralInstance {
            owner,
            key: name.clone(),
            singleton,
            assignment: DriverAssignment {
                module,
                hw: peripheral.hw.clone(),
                clock_hz,
                watchdog_ticks,
                gpio_cs_pcs: peripheral.gpio_cs_pcs,
                pins,
                devices,
            },
            interrupts,
        });
    }

    // Deterministic emit order regardless of the config map iteration order.
    instances.sort_by(|a, b| a.key.cmp(&b.key));
    gpios.sort_by(|a, b| a.name.cmp(&b.name));

    Ok(Peripherals {
        hal_crate: hal_crate_path(&target.chip),
        family: target.family,
        instances,
        gpios,
    })
}

fn driver_module(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "adc" => "adc",
        "can" | "fdcan" => "can",
        "dma_channel" => "dma",
        "i2c" | "lpi2c" => "i2c",
        "i3c" => "i3c",
        "lptim" => "lptim",
        "lptmr" => "lptmr",
        "lpspi" | "spi" => "spi",
        "tim" | "tpm" => "timer",
        "lpuart" | "usart" => "uart",
        "iwdg" | "wdog" => "watchdog",
        _ => return None,
    })
}

fn claim_field(
    names: &mut HashMap<(VisibleCore, String), String>,
    core: VisibleCore,
    name: String,
    site: &str,
) -> Result<(), CfgError> {
    if let Some(first) = names.insert((core, name.clone()), site.to_owned()) {
        return Err(CfgError::InvalidName(format!(
            "{site} and {first} both generate field '{name}' on {core}"
        )));
    }
    Ok(())
}

fn peripheral_pad(ir: &SystemIr, id: ResourceId) -> Result<Pad, CfgError> {
    let entry = &ir[id];
    if let (ResourceKey::Pad(name), ResourceInfo::Pad { electrical, .. }) =
        (&entry.key, &entry.info)
    {
        return Ok(Pad {
            name: name.clone(),
            config: *electrical,
        });
    }
    Err(CfgError::Manifest(format!(
        "{} has no resolved pad route",
        entry.key
    )))
}

fn gpio_pad(ir: &SystemIr, id: ResourceId) -> Result<Pad, CfgError> {
    if let ResourceInfo::GpioPin { pad, .. } = ir[id].info {
        return peripheral_pad(ir, pad);
    }
    unreachable!("validated GPIO pin")
}

fn lower_device(ir: &SystemIr, device: &ir::AttachedDevice) -> Result<Device, CfgError> {
    let kind = match device.kind {
        ir::DeviceKind::Spi {
            ref cs,
            mode,
            bit_order,
            frequency,
            active,
        } => {
            let cs = match *cs {
                ir::Select::Hardware(index) => Select::Hardware(index),
                ir::Select::Gpio(id) => Select::Gpio(gpio_pad(ir, id)?),
            };
            DeviceKind::Spi {
                cs,
                mode,
                bit_order,
                frequency: frequency.unwrap_or(1_000_000),
                active,
            }
        }
        ir::DeviceKind::I2c { address } => DeviceKind::I2c(address),
        ir::DeviceKind::I3c {
            static_address,
            pid,
            assigned_address,
        } => DeviceKind::I3c {
            static_address,
            pid,
            assigned_address,
        },
        ir::DeviceKind::Uart { baud, max_baud } => {
            let baud = baud.unwrap_or_else(|| max_baud.map_or(115_200, |max| max.min(115_200)));
            DeviceKind::Uart { baud, max_baud }
        }
    };
    Ok(Device {
        name: device.name.clone(),
        kind,
    })
}

fn watchdog_ticks(
    family: Family,
    seconds: Option<u32>,
    clock_hz: Option<u32>,
    site: &str,
) -> Result<u16, CfgError> {
    let stm = family == Family::Stm32mp2;
    let max = if stm { 0x0fff } else { u16::MAX };
    let Some(seconds) = seconds else {
        return Ok(max);
    };
    let ticks = if stm {
        (u64::from(seconds) * u64::from(clock_hz.unwrap_or(32_000))).div_ceil(256) - 1
    } else {
        let clock_hz = clock_hz.ok_or_else(|| CfgError::Manifest(format!(
            "{site}.timeout: declare the watchdog's board clock rate before setting a timeout in seconds"
        )))?;
        u64::from(seconds) * u64::from(clock_hz)
    };
    if ticks > u64::from(max) || (!stm && ticks < 3) {
        return Err(CfgError::PeripheralProperty(format!(
            "{site}.timeout is outside the watchdog's default prescaler range"
        )));
    }
    Ok(ticks as u16)
}

/// The endpoint root seeds the debug ELF path until the builder knows the artifact path.
fn endpoint_artifact(
    config: &consortium_data::config::Config,
    core: VisibleCore,
) -> Option<String> {
    config
        .endpoints
        .iter()
        .find(|(party, _)| party.core() == core)
        .map(|(_, root)| root.clone())
}

/// The IRQ a doorbell assigns to `party`, if the database lists that exact party
/// (matching secure/non-secure and instance index).
fn party_irq(doorbell: &HardwareDoorbellPeripheral, party: Party) -> Option<u32> {
    doorbell
        .parties
        .iter()
        .find(|entry| entry.core == party)
        .map(|entry| entry.irq)
}

/// Single-window bells use the descriptor role to select the register bank.
fn bank(window: &ResourceKey, role: DoorbellRingerSide) -> DoorbellRingerSide {
    match window {
        ResourceKey::DoorbellWindow {
            side: WindowSide::Shared,
            ..
        } => role,
        ResourceKey::DoorbellWindow {
            side: WindowSide::A,
            ..
        } => DoorbellRingerSide::Primary,
        ResourceKey::DoorbellWindow {
            side: WindowSide::B,
            ..
        } => DoorbellRingerSide::Secondary,
        _ => unreachable!("verified doorbell window"),
    }
}

/// The controller-core physical-base map for a doorbell: like
/// [`controller_bases`], but each party maps to *its own* register window
/// rather than sharing one base. Manifest resolution has already rejected a
/// party the doorbell does not list.
fn controller_doorbell_bases(
    doorbell: &HardwareDoorbellPeripheral,
    parties: [Party; 2],
    alias: impl Fn(bool) -> u32,
) -> HashMap<VisibleCore, u32> {
    parties
        .into_iter()
        .filter(|party| party.core() != VisibleCore::Ap)
        .filter_map(|party| {
            let entry = doorbell.parties.iter().find(|entry| entry.core == party)?;
            Some((party.core(), entry.memory + alias(party_secure(party))))
        })
        .collect()
}

/// The controller-core physical-base map for an address: every participant that
/// is not the AP maps to `base` plus the alias for that party's security world
/// (the AP resolves through UIO instead).
fn controller_bases(
    parties: [Party; 2],
    base: u32,
    alias: impl Fn(bool) -> u32,
) -> HashMap<VisibleCore, u32> {
    parties
        .into_iter()
        .filter(|party| party.core() != VisibleCore::Ap)
        .map(|party| (party.core(), base + alias(party_secure(party))))
        .collect()
}

/// Whether `party` accesses the bus from the secure world.
fn party_secure(party: Party) -> bool {
    match party {
        Party::AcoreSecure => true,
        Party::AcoreNonSecure => false,
        Party::Mcore { secure, .. } => secure,
    }
}

/// The type of the chip memory region holding `base`. Validation has already
/// placed every window inside one; `Sram` is only the fallback for code paths
/// that run on an unvalidated session.
fn memory_type(database: &ChipDatabase, base: u32) -> MemoryRegionType {
    database
        .memory
        .regions
        .iter()
        .find(|region| region.contains(base, 0))
        .map_or(MemoryRegionType::Sram, |region| region.r#type)
}

/// The alias offset a core in the given security world adds to `base`: the
/// chip's memory alias for SRAM windows, `0` for DRAM (which every core
/// addresses physically) or when the chip declares no alias.
pub(crate) fn memory_alias(database: &ChipDatabase, base: u32, secure: bool) -> u32 {
    if !memory_type(database, base).aliased() {
        return 0;
    }
    database
        .memory
        .aliases
        .iter()
        .find(|alias| alias.secure == secure)
        .map_or(0, |alias| alias.offset)
}

/// The peripheral (doorbell) alias base for the given security world, or `0` if
/// the chip declares none.
pub(crate) fn peripheral_alias(database: &ChipDatabase, secure: bool) -> u32 {
    database
        .peripheral
        .aliases
        .iter()
        .find(|alias| alias.secure == secure)
        .map_or(0, |alias| alias.address)
}

/// Lower the signals that the async constructors use. Other signals
/// (CAN error/IT1, I3C wakeup, ADC watchdog, GPIO edges) have no typed handler.
fn peripheral_interrupts(
    map: &crate::chipmap::ChipMap,
    entry: &crate::chipmap::PeripheralEntry,
) -> Vec<PeripheralInterrupt> {
    // On cores without a PAC table, preserve the legacy raw I2C enable.
    if !map.has_pac_interrupts() && !matches!(entry.kind(), "i2c" | "lpi2c") {
        return Vec::new();
    }
    let (module, signal) = match entry.kind() {
        "i2c" | "lpi2c" => ("i2c", None),
        "lpuart" | "usart" => ("uart", None),
        "lpspi" | "spi" => ("spi", None),
        "can" => ("can", None),
        "fdcan" => ("can", Some("IT0")),
        "i3c" => ("i3c", None),
        "dma_channel" => ("dma", None),
        "lptmr" => ("lptmr", None),
        "lptim" => ("lptim", None),
        "adc"
            if entry
                .irqs
                .iter()
                .any(|line| line.signal.as_deref() == Some("EOC")) =>
        {
            ("adc", Some("EOC"))
        }
        "adc" => ("adc", None),
        _ => return Vec::new(),
    };
    let Some(irq) = entry
        .irqs
        .iter()
        .find(|line| line.signal.as_deref() == signal)
    else {
        return Vec::new();
    };
    let mut interrupts = vec![driver_interrupt(
        map,
        &irq.irq,
        PeripheralHandler::Driver(module),
    )];
    if module == "uart" {
        // Both handlers are safe on the same line: each checks the mode of
        // the live driver before touching the peripheral.
        interrupts.push(driver_interrupt(
            map,
            &irq.irq,
            PeripheralHandler::BufferedUart,
        ));
    }
    interrupts
}

/// A driver binds the CPU vector and its constructor enables the actual source.
/// The edge and line of a controller-core GPIO with `interrupt`: the pin's
/// EXTI1 line on STM32MP2, its port's interrupt 1 on i.MX (decided 2026-12-19,
/// SUP-D1). The resolver has already rejected the CM0+.
fn gpio_interrupt(
    ir: &SystemIr,
    pin: ResourceId,
    owner: VisibleCore,
    pad: &Pad,
    edge: Edge,
    site: &str,
) -> Result<(Edge, PeripheralInterrupt), CfgError> {
    let ResourceInfo::GpioPin { ref port, line, .. } = ir[pin].info else {
        unreachable!("validated GPIO pin")
    };
    let target = ir.target();
    let (irq, handler) = if target.family == Family::Stm32mp2 {
        (format!("EXTI1_{line}"), pad.name.clone())
    } else {
        (format!("{port}_1"), port.clone())
    };
    let map = target
        .chipmap(owner)?
        .ok_or_else(|| CfgError::GpioRule(format!("{site}: {owner} has no chip map")))?;
    let entry = map
        .irq(&irq)
        .ok_or_else(|| CfgError::GpioRule(format!("{site}: {owner} does not receive {irq}")))?;
    Ok((
        edge,
        driver_interrupt(map, entry, PeripheralHandler::Gpio(handler)),
    ))
}

fn driver_interrupt(
    map: &crate::chipmap::ChipMap,
    irq: &crate::chipmap::IrqEntry,
    handler: PeripheralHandler,
) -> PeripheralInterrupt {
    let steering = map.steering(irq);
    let line = match steering {
        Some(route) => InterruptLine {
            number: u32::from(route.line),
            variant: Some(format!("IRQSTEER_{}", route.output)),
        },
        None => InterruptLine {
            number: u32::from(irq.number),
            variant: map.has_pac_interrupts().then(|| irq.name.clone()),
        },
    };
    PeripheralInterrupt {
        line,
        steering,
        handler,
    }
}

/// Records a doorbell's participating cores, creating the [`HardwareDoorbell`]
/// on first sight and merging later hits. Each entry is a
/// `(core, irq, channel, side)`: the channel is added to the doorbell's used
/// set, the IRQ (when known) is mapped to the core for NVIC enablement, and the
/// side is mapped to the core so the generated vector forwards with the right
/// marker.
fn record_bell(
    bells: &mut Vec<HardwareDoorbell>,
    key: &str,
    address: &Address,
    meta: DoorbellMeta,
    entries: impl IntoIterator<Item = (VisibleCore, Option<u32>, u8, DoorbellRingerSide)>,
) {
    let bell = match bells.iter_mut().find(|bell| bell.name == key) {
        Some(bell) => bell,
        None => {
            bells.push(HardwareDoorbell {
                name: key.to_string(),
                address: address.clone(),
                r#type: meta.r#type,
                id: meta.id,
                channels: Vec::new(),
                irq: HashMap::new(),
                side: HashMap::new(),
            });
            bells.last_mut().expect("just pushed")
        }
    };

    for (core, irq, channel, side) in entries {
        if !bell.channels.contains(&channel) {
            bell.channels.push(channel);
        }
        if let Some(irq) = irq {
            bell.irq.insert(core, InterruptLine::new(irq));
        }
        bell.side.insert(core, side);
    }
}

#[cfg(test)]
mod tests;
