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

//! Hardware resources, their grants, and the functions that use them.

use std::{collections::BTreeMap, fmt, ops};

use consortium_data::{chipmap::ClockGate, signal::Mux};
use consortium_data::{
    config::{
        BitOrder, Edge, GpioMode, GpioUse, Initial, MemoryRegion, OscillatorMode, PadConfig, Party,
        Polarity, TimerFunction, VisibleCore, codec::Codec, dbg::DbgMode,
    },
    database::{DoorbellWindow, HardwareDoorbellPeripheral},
};

use crate::{
    analysis::memory_layout::RemoteprocMemoryLayout, emit::rust::ipc::DoorbellRingerSide,
    source::ManifestPath, target::Target,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceId(pub(crate) usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WindowSide {
    Shared,
    A,
    B,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResourceKey {
    Peripheral(String),
    DmaChannel(String),
    Pad(String),
    DoorbellChannel {
        block: String,
        chan: u32,
    },
    DoorbellWindow {
        block: String,
        side: WindowSide,
    },
    Memory(String),
    GpioPin(String),
    GpioPort(String),
    /// An EXTI line on controller `controller` (1 or 2): the CM0+ reaches
    /// only EXTI2, every other core EXTI1, so the two never collide.
    ExtiLine {
        controller: u8,
        line: u8,
    },
    Clock(String),
}

impl fmt::Display for ResourceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Peripheral(name) => write!(f, "peripheral {name}"),
            Self::DmaChannel(name) => write!(f, "DMA channel {name}"),
            Self::Pad(name) => write!(f, "pad {name}"),
            Self::DoorbellChannel { block, chan } => write!(f, "{block} line {chan}"),
            Self::DoorbellWindow { block, side } => write!(f, "{block} register window {side:?}"),
            Self::Memory(name) => f.write_str(name),
            Self::GpioPin(pad) => write!(f, "GPIO pin {pad}"),
            Self::GpioPort(port) => write!(f, "GPIO port {port}"),
            Self::ExtiLine { controller, line } => write!(f, "EXTI{controller} line {line}"),
            Self::Clock(node) => write!(f, "clock {node}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformUser {
    TimeDriver,
    ScmiAgent,
    ClockTree,
    SecureStage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Core(VisibleCore),
    Platform(PlatformUser),
    Bsp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Ro,
    Rw,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    Declared,
    Generated {
        by: PlatformUser,
    },
    Implied {
        by: ResourceKey,
    },
    Imported {
        file: std::path::PathBuf,
        line: usize,
        node: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub path: ManifestPath,
    pub reason: Reason,
}

#[derive(Debug, Clone)]
pub struct Grant {
    pub owner: Owner,
    pub access: Access,
    pub origin: Origin,
}

#[derive(Debug, Clone)]
pub enum ResourceInfo {
    Unknown,
    Error,
    Intrinsic,
    Clock(Box<ClockInfo>),
    Peripheral {
        singleton: String,
    },
    Pad {
        mux: Mux,
        electrical: PadConfig,
    },
    GpioPin {
        pad: ResourceId,
        port: String,
        line: u8,
    },
    Doorbell {
        database_index: usize,
    },
    SharedMemory(MemoryRegion),
    RemoteprocMemory {
        origin: u64,
        length: u64,
        reserved: bool,
    },
}

#[derive(Debug, Clone, Default)]
pub struct ClockInfo {
    pub parent: Option<ResourceId>,
    pub gate: Option<ClockGate>,
    pub setting: ClockSetting,
    pub rate: Rate,
    pub accuracy: ClockAccuracy,
    pub board_origin: Option<ClockBoardOrigin>,
    pub declaration: Option<ManifestPath>,
    pub check: bool,
    pub expectations: Vec<ClockExpectation>,
    pub requests: Vec<ClockRequest>,
}

#[derive(Debug, Clone, Default)]
pub enum ClockSetting {
    #[default]
    Board,
    Oscillator(Option<OscillatorMode>),
    Root {
        div: u32,
    },
    Divider {
        div: u32,
    },
    Mux,
    Gate,
    /// An STM32MP2 timer group: a multiple of its APB parent
    /// (`consortium_data::clock::stm32_timer_group_mul`).
    TimerGroup {
        mul: u32,
    },
    InternalOscillator {
        freqsel: Option<u8>,
    },
    Stm32Pll {
        frefdiv: u8,
        fbdiv: u16,
        frac: u32,
        postdiv1: u8,
        postdiv2: u8,
    },
    ImxPll {
        mfi: u16,
        mfn: i32,
        mfd: u32,
        rdiv: u8,
        odiv: u8,
    },
}

/// Bounds of a clock derived from an internal oscillator.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ClockAccuracy {
    /// No internal-oscillator accuracy applies.
    #[default]
    Unspecified,
    Range {
        min_hz: u32,
        max_hz: u32,
    },
    /// An internal source exists but the current trim or clock setting has no verified bound.
    Unbounded,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Rate {
    Fixed(u32),
    Derived(u32),
    Board(u32),
    Stated(u32),
    #[default]
    Unknown,
}

impl Rate {
    pub fn hertz(self) -> Option<u32> {
        match self {
            Self::Fixed(hz) | Self::Derived(hz) | Self::Board(hz) | Self::Stated(hz) => Some(hz),
            Self::Unknown => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClockBoardOrigin {
    pub file: std::path::PathBuf,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct ClockExpectation {
    pub rate: u32,
    pub min: u32,
    pub max: u32,
    pub check: bool,
    pub origin: ManifestPath,
}

#[derive(Debug, Clone)]
pub struct ClockRequest {
    pub rate: u32,
    pub source: Option<ResourceId>,
    pub check: bool,
    pub origin: ManifestPath,
}

#[derive(Debug, Clone)]
pub struct Resource {
    pub key: ResourceKey,
    pub info: ResourceInfo,
    pub grants: Vec<Grant>,
}

#[derive(Debug, Clone)]
pub struct IpcEndpoint {
    pub party: Party,
    pub window: ResourceId,
    pub data: ResourceId,
    pub ack: Option<ResourceId>,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct IpcChannel {
    pub name: String,
    /// The manifest order fixes UIO mmap indices, even after functions are sorted.
    pub declaration: usize,
    pub memory: ResourceId,
    pub endpoints: [IpcEndpoint; 2],
    pub instance: Option<u8>,
    pub mtu: u32,
    pub codec: Codec,
    pub cached: bool,
}

#[derive(Debug, Clone)]
pub struct Driver {
    pub name: String,
    pub instance: ResourceId,
    pub pins: Vec<(String, ResourceId)>,
    pub hw: HwConfig,
    pub devices: Vec<AttachedDevice>,
    /// Native i.MX PCS held unrouted while using a GPIO chip select.
    pub gpio_cs_pcs: Option<u8>,
    pub clock: Option<ResourceId>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HwConfig {
    pub frequency: Option<u32>,
    pub i2c_frequency: Option<u32>,
    pub scl_rising_time_ns: Option<u32>,
    pub scl_falling_time_ns: Option<u32>,
    pub swap_rx_tx: Option<bool>,
    pub rs485_rts_delay: Option<[u32; 2]>,
    pub timeout: Option<u32>,
    pub timer_function: Option<TimerFunction>,
    pub channels: BTreeMap<String, u8>,
}

#[derive(Debug, Clone)]
pub struct AttachedDevice {
    pub name: String,
    pub compatible: Option<String>,
    pub kind: DeviceKind,
}

#[derive(Debug, Clone)]
pub enum DeviceKind {
    Spi {
        cs: Select,
        mode: u8,
        bit_order: BitOrder,
        frequency: Option<u32>,
        active: Polarity,
    },
    I2c {
        address: u16,
    },
    I3c {
        static_address: Option<u8>,
        pid: Option<u64>,
        assigned_address: Option<u8>,
    },
    Uart {
        baud: Option<u32>,
        max_baud: Option<u32>,
    },
}

#[derive(Debug, Clone)]
pub enum Select {
    Hardware(u8),
    Gpio(ResourceId),
}

#[derive(Debug, Clone)]
pub struct Gpio {
    pub name: String,
    pub pin: ResourceId,
    pub exti: Option<ResourceId>,
    pub mode: Option<GpioMode>,
    pub active: Polarity,
    pub initial: Option<Initial>,
    pub interrupt: Option<Edge>,
    pub use_: Option<GpioUse>,
}

#[derive(Debug, Clone)]
pub enum Function {
    Driver(Driver),
    Gpio(Gpio),
    IpcChannel(IpcChannel),
    Wired {
        core: VisibleCore,
        link: Box<consortium_data::config::ipc::WiredChannel>,
        port: ResourceId,
        /// Receive channel and its dedicated SRAM window.
        dma: Option<(ResourceId, ResourceId)>,
    },
    DebugRing {
        core: VisibleCore,
        memory: ResourceId,
        mtu: u32,
    },
    Remoteproc {
        core: VisibleCore,
        regions: Vec<ResourceId>,
    },
    TimeDriver {
        core: VisibleCore,
        /// The timer peripheral, or `None` for the core's own SysTick, which is
        /// no chip resource (SUP-D5).
        timer: Option<ResourceId>,
        clock: Option<ResourceId>,
    },
    SecureStage {
        core: VisibleCore,
        /// The secure boot/code window and the secure system TCM window.
        regions: [ResourceId; 2],
    },
    ScmiAgent {
        core: VisibleCore,
        /// Index into the target's platform SCMI records.
        record: usize,
        window: ResourceId,
        /// Doorbell line and SMT memory resource for each channel.
        channels: Vec<(ResourceId, ResourceId)>,
    },
}

impl Function {
    pub(crate) fn sort_key(&self) -> (u8, String, usize) {
        match self {
            Self::Driver(driver) => (0, driver.name.clone(), 0),
            Self::IpcChannel(channel) => (1, channel.name.clone(), channel.declaration),
            Self::Wired { link, .. } => (8, link.name.clone(), 0),
            Self::DebugRing { core, .. } => (2, core.to_string(), 0),
            Self::Remoteproc { core, .. } => (3, core.to_string(), 0),
            Self::TimeDriver { core, .. } => (4, core.to_string(), 0),
            Self::Gpio(gpio) => (5, gpio.name.clone(), 0),
            Self::ScmiAgent { core, record, .. } => (6, core.to_string(), *record),
            Self::SecureStage { core, .. } => (7, core.to_string(), 0),
        }
    }

    pub(crate) fn map_resources(&mut self, map: impl Fn(ResourceId) -> ResourceId) {
        match self {
            Self::Driver(driver) => {
                driver.instance = map(driver.instance);
                driver.clock = driver.clock.map(&map);
                for (_, id) in &mut driver.pins {
                    *id = map(*id);
                }
                for device in &mut driver.devices {
                    if let DeviceKind::Spi {
                        cs: Select::Gpio(id),
                        ..
                    } = &mut device.kind
                    {
                        *id = map(*id);
                    }
                }
            }
            Self::Gpio(gpio) => {
                gpio.pin = map(gpio.pin);
                gpio.exti = gpio.exti.map(&map);
            }
            Self::IpcChannel(channel) => {
                channel.memory = map(channel.memory);
                for endpoint in &mut channel.endpoints {
                    endpoint.window = map(endpoint.window);
                    endpoint.data = map(endpoint.data);
                    endpoint.ack = endpoint.ack.map(&map);
                }
            }
            Self::Wired { port, dma, .. } => {
                *port = map(*port);
                if let Some((channel, memory)) = dma {
                    *channel = map(*channel);
                    *memory = map(*memory);
                }
            }
            Self::DebugRing { memory, .. } => *memory = map(*memory),
            Self::SecureStage { regions, .. } => {
                for id in regions {
                    *id = map(*id);
                }
            }
            Self::Remoteproc { regions, .. } => {
                for id in regions {
                    *id = map(*id);
                }
            }
            Self::TimeDriver { timer, clock, .. } => {
                *timer = timer.map(&map);
                *clock = clock.map(&map);
            }
            Self::ScmiAgent {
                window, channels, ..
            } => {
                *window = map(*window);
                for (line, shmem) in channels {
                    *line = map(*line);
                    *shmem = map(*shmem);
                }
            }
        }
    }
}

/// A resolved RPMsg service, independent of CIPC slots and UIO mappings.
#[derive(Debug, Clone)]
pub(crate) struct RpmsgChannel {
    pub name: String,
    pub host_type: String,
    pub remote_type: String,
    pub host_foreign: bool,
    pub remote_foreign: bool,
    pub address: Option<u32>,
    pub service: String,
    pub mtu: u32,
    pub codec: Codec,
    pub core: VisibleCore,
    pub index: u32,
    pub compatible: String,
    pub bus: consortium_data::database::schema::RpmsgBus,
    /// Optional dedicated debug service on this link (address, frame limit).
    pub debug: Option<(u32, u8)>,
}

impl RpmsgChannel {
    /// The mailbox register bank the controller drives.
    pub(crate) fn controller_side(&self) -> DoorbellRingerSide {
        match self.bus.window {
            Some(DoorbellWindow::A) => DoorbellRingerSide::Primary,
            Some(DoorbellWindow::B) | None => DoorbellRingerSide::Secondary,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SystemIr {
    pub(crate) rpmsg: Vec<RpmsgChannel>,
    pub(crate) target: Target,
    pub(crate) resources: Vec<Resource>,
    pub(crate) index: BTreeMap<ResourceKey, ResourceId>,
    pub(crate) functions: Vec<Function>,
    pub(crate) debug_mode: DbgMode,
    // SUP-B1.1 keeps the existing linker/ELF model. SUP-B1.2 will move it into MemoryLayout.
    pub(crate) remoteproc: std::collections::HashMap<VisibleCore, RemoteprocMemoryLayout>,
}

impl SystemIr {
    pub fn target(&self) -> &Target {
        &self.target
    }
    pub fn resources(&self) -> &[Resource] {
        &self.resources
    }
    pub fn functions(&self) -> &[Function] {
        &self.functions
    }
    pub fn resource_id(&self, key: &ResourceKey) -> Option<ResourceId> {
        self.index.get(key).copied()
    }
    pub fn resource(&self, id: ResourceId) -> Option<&Resource> {
        self.resources.get(id.0)
    }

    pub fn clock(&self, id: ResourceId) -> Option<&ClockInfo> {
        match &self.resource(id)?.info {
            ResourceInfo::Clock(info) => Some(info),
            _ => None,
        }
    }

    pub(crate) fn memory(&self, id: ResourceId) -> MemoryRegion {
        let ResourceInfo::SharedMemory(memory) = self[id].info else {
            unreachable!("verified shared memory")
        };
        memory
    }

    pub(crate) fn doorbell(&self, id: ResourceId) -> &HardwareDoorbellPeripheral {
        let ResourceInfo::Doorbell { database_index } = self[id].info else {
            unreachable!("verified doorbell")
        };
        &self.target.database.peripheral.doorbells[database_index]
    }

    pub(crate) fn line(&self, id: ResourceId) -> u32 {
        let ResourceKey::DoorbellChannel { chan, .. } = self[id].key else {
            unreachable!("verified doorbell line")
        };
        chan
    }
}

impl ops::Index<ResourceId> for SystemIr {
    type Output = Resource;
    fn index(&self, index: ResourceId) -> &Self::Output {
        &self.resources[index.0]
    }
}

pub(crate) struct IrBuilder(pub(crate) SystemIr);

impl IrBuilder {
    pub(crate) fn new(target: Target) -> Self {
        Self(SystemIr {
            target,
            resources: Vec::new(),
            index: BTreeMap::new(),
            functions: Vec::new(),
            debug_mode: DbgMode::default(),
            remoteproc: Default::default(),
            rpmsg: Vec::new(),
        })
    }

    pub(crate) fn claim(
        &mut self,
        key: ResourceKey,
        info: ResourceInfo,
        grant: Grant,
    ) -> ResourceId {
        let id = self.intern(key, info);
        let grants = &mut self.0.resources[id.0].grants;
        if !grants
            .iter()
            .any(|existing| existing.owner == grant.owner && existing.origin == grant.origin)
        {
            grants.push(grant);
        }
        id
    }

    pub(crate) fn intern(&mut self, key: ResourceKey, info: ResourceInfo) -> ResourceId {
        *self.0.index.entry(key.clone()).or_insert_with(|| {
            let id = ResourceId(self.0.resources.len());
            self.0.resources.push(Resource {
                key,
                info,
                grants: Vec::new(),
            });
            id
        })
    }
}
