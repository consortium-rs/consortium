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

use std::num::NonZeroU32;

use thiserror::Error;

/// " p. 5, 7", or nothing when the chip data cites no page.
fn cite<T: ToString>(pages: impl IntoIterator<Item = T>) -> String {
    let pages: Vec<_> = pages.into_iter().map(|page| page.to_string()).collect();
    if pages.is_empty() {
        String::new()
    } else {
        format!(" p. {}", pages.join(", "))
    }
}

fn available_doorbells(chip: &str, available: &str, trm: &str) -> String {
    if available.is_empty() {
        format!(": chip '{chip}' has no doorbells")
    } else {
        format!(
            " on chip '{chip}'. Available doorbells: {available}. \
             Refer to the TRM ({trm})."
        )
    }
}

#[derive(Error, Debug, PartialEq, Eq, Clone, Hash)]
pub enum CfgError {
    #[error("{0}")]
    ClockOption(String),
    #[error("{0}")]
    BoardClockClaim(String),
    #[error("{0}")]
    ClockLimit(String),
    #[error("clock node or source '{0}' is unavailable on this chip")]
    UnknownClock(String),
    #[error("{0}")]
    ClockConflict(String),
    #[error("{0}")]
    ClockPll(String),
    #[error("{0}")]
    UnreadableClock(String),
    #[error("{0}")]
    UncheckedClock(String),
    #[error("{0}")]
    ClockExpectation(String),
    #[error("{message}")]
    ImpreciseClock {
        message: String,
        tolerance: Option<u32>,
    },
    #[error("{0}")]
    ClockOscillator(String),
    #[error("{message}")]
    BoardClockExpectation {
        message: String,
        file: std::path::PathBuf,
        line: usize,
    },
    #[error("{message}")]
    BoardClock {
        message: String,
        file: std::path::PathBuf,
        line: usize,
    },

    #[error("{0}")]
    PadConfig(String),
    #[error("{0}")]
    GpioRule(String),
    #[error("{0}")]
    PeripheralProperty(String),
    #[error("{0}")]
    BusDevice(String),
    #[error("pad {pad} is already used by BSP node {node} ({file}:{line})")]
    BspPad {
        pad: String,
        node: String,
        file: std::path::PathBuf,
        line: usize,
    },
    #[error("{0}")]
    InvalidName(String),
    #[error("Linux suspend configuration is unavailable for manifest-managed pins")]
    SuspendUnsupported,
    #[error("Linux suspend is unsupported: TF-A reinitializes {domain}, which contains {resource}")]
    SecureStageSuspend { resource: String, domain: String },

    #[error("failed to parse Consortium manifest: {0}")]
    Manifest(String),

    /// Chip-family database and per-core chip-map resolution errors, raised by
    /// the `consortium-data` loaders.
    #[error(transparent)]
    Data(#[from] consortium_data::DataError),

    /// A vendor device-tree source failed to parse while building the merged
    /// Linux device tree.
    #[error("failed to parse device-tree source '{file}': {detail}")]
    DtsParse {
        /// The offending file name.
        file: String,
        /// The parser's diagnostic.
        detail: String,
    },

    #[error(
        "doorbell '{name}' is not available{}",
        available_doorbells(chip, available, trm)
    )]
    UnknownDoorbell {
        name: String,
        chip: String,
        /// Reference manual URL for the chip.
        trm: String,
        /// Pre-rendered list of supported doorbells with their TRM pages. Empty for a
        /// chip without any.
        available: String,
    },

    #[error("peripheral '{0}' is owned by '{1}', which is not a core on chip '{2}'")]
    OwnerNotVisible(String, String, String),

    #[error("[endpoints] names core '{core}', but chip '{chip}' has {available}")]
    EndpointNotVisible {
        core: String,
        chip: String,
        /// The chip's controller cores in words, such as "only one cm33 core".
        available: String,
    },

    #[error(
        "peripheral '{name}' is not accessible from core '{core}' on chip '{chip}'. \
         Only peripherals present in that core's peripheral map may be assigned to it"
    )]
    PeripheralNotOnCore {
        name: String,
        core: String,
        chip: String,
    },

    #[error(
        "peripheral '{peripheral}' pin '{signal}': no pad on chip '{chip}' carries \
         {function}. Pin keys are the signal names from the datasheet's alternate-function \
         table (e.g. `tx`, `sda`, `mosi`)"
    )]
    PinSignalUnknown {
        peripheral: String,
        signal: String,
        function: String,
        chip: String,
    },

    #[error(
        "peripheral '{peripheral}' pin '{signal}' = \"{pad}\": that pad cannot carry \
         {function}. Pads that can: {allowed}"
    )]
    PinCannotCarry {
        peripheral: String,
        signal: String,
        pad: String,
        function: String,
        allowed: String,
    },

    #[error(
        "peripheral '{peripheral}' pin '{signal}' = \"{pad}\": pad is not bonded out in \
         chip '{chip}''s {package} package"
    )]
    PinNotInPackage {
        peripheral: String,
        signal: String,
        pad: String,
        package: String,
        chip: String,
    },

    #[error("pad \"{pad}\" is assigned twice: to {first} and to {second}")]
    PinConflict {
        pad: String,
        first: String,
        second: String,
    },

    #[error("IPC channel endpoint '{0}' names core '{1}', which is not visible on chip '{2}'")]
    IpcEndpointNotVisible(String, String, String),

    #[error(
        "doorbell '{doorbell}' does not configure party '{party}' on chip '{chip}'. \
         Configured parties: {available}. Check the doorbell party table in the TRM ({trm}){}",
        cite(page)
    )]
    DoorbellPartyUnavailable {
        doorbell: String,
        party: String,
        chip: String,
        available: String,
        trm: String,
        page: Option<NonZeroU32>,
    },

    #[error(
        "doorbell '{doorbell}' channel {channel} is unavailable on chip '{chip}'. \
         Valid channels are 0..{channels}. Check the channel table in the TRM ({trm}){}",
        cite(page)
    )]
    DoorbellChannelUnavailable {
        doorbell: String,
        channel: u32,
        channels: u32,
        chip: String,
        trm: String,
        page: Option<NonZeroU32>,
    },

    #[error(
        "doorbell '{doorbell}' channel {channel} is assigned more than once: \
         '{first_party}' and '{second_party}' both use it"
    )]
    DoorbellChannelDuplicate {
        doorbell: String,
        channel: u32,
        first_party: String,
        second_party: String,
    },

    #[error(
        "[dbg.ap] is not allowed: the application processor is always the debug host, \
         not a logger. Declare a coprocessor logger such as [dbg.cm33] instead"
    )]
    DbgHostNotLoggable,

    #[error("[dbg.{core}] names core '{core}', which is not a coprocessor on chip '{chip}'")]
    DbgCoreNotVisible { core: String, chip: String },

    #[error("no memory region set")]
    MemoryRegionNotSet,

    #[error("UIO device '{device}' exposes {found} mappings, but Linux UIO supports at most {max}")]
    UioMmapLimit {
        device: String,
        found: usize,
        max: usize,
    },

    #[error(
        "{region} lies in chip '{chip}' memory region '{window}', which core '{core}' cannot access \
         (accessible to: {visible}); move it to a region every core using it can reach"
    )]
    RegionNotVisible {
        region: String,
        window: String,
        core: String,
        visible: String,
        chip: String,
    },

    #[error(
        "{region} spans {base:#x}..{end:#x}, which is not contained in any memory region of chip '{chip}'. \
         Check the SRAM memory map in the TRM ({trm}){}",
        cite(pages)
    )]
    RegionOutOfBounds {
        region: String,
        base: u32,
        end: u32,
        chip: String,
        /// Reference manual URL for the chip.
        trm: String,
        /// TRM pages documenting the memory map.
        pages: Vec<u32>,
    },

    #[error("{a} ({a_base:#x}..{a_end:#x}) overlaps {b} ({b_base:#x}..{b_end:#x})")]
    RegionOverlap {
        a: String,
        a_base: u32,
        a_end: u32,
        b: String,
        b_base: u32,
        b_end: u32,
    },

    #[error("{region} has zero length")]
    RegionEmpty { region: String },

    #[error(
        "{region} ({base:#x}, len {length:#x}) is not a valid MPU region: {requirement}. \
         ARMv7-M/ARMv8-M MPU regions must have a power-of-two size of at least 32 bytes, with the \
         base aligned to the size"
    )]
    RegionNotMpuAligned {
        region: String,
        base: u32,
        length: u32,
        /// The specific constraint that failed.
        requirement: &'static str,
    },

    #[error(
        "{region} ({base:#x}, len {length:#x}) is not cache-line aligned: {requirement}. \
         Cached shared-memory regions must start and end on 64-byte boundaries"
    )]
    RegionNotCacheAligned {
        region: String,
        base: u32,
        length: u32,
        /// The specific constraint that failed.
        requirement: &'static str,
    },

    #[error(
        "ipc channel '{channel}' enables controller-side caching on '{core}', but only Cortex-M7 \
         cores in the supported chip set have an L1 data cache"
    )]
    IpcCacheUnsupported { channel: String, core: String },

    #[error(
        "ipc channel '{channel}' shared-memory region is {length:#x} bytes, but MTU {mtu} requires \
         at least {required:#x} bytes for the aligned descriptor and bidirectional slot pair"
    )]
    IpcRegionTooSmall {
        channel: String,
        length: u32,
        mtu: u32,
        required: usize,
    },

    #[error(
        "ipc channel '{channel}' sets config.ack, so party '{party}' must declare an ack_chan. \
         Acknowledgement needs a dedicated doorbell line because each line carries one waiter"
    )]
    IpcAckChannelMissing { channel: String, party: String },

    #[error(
        "ipc channel '{channel}' party '{party}' declares an ack_chan, but the channel does not set config.ack"
    )]
    IpcAckChannelUnexpected { channel: String, party: String },

    #[error("[remoteproc.{core}] has no loader contract for chip '{chip}'")]
    RemoteprocNoContract { core: String, chip: String },

    #[error("[remoteproc.{core}] is not a visible core name")]
    RemoteprocInvalidCore { core: String },

    #[error("[remoteproc.{core}] requires an [endpoints] firmware entry for `{core}`")]
    RemoteprocNoEndpoint { core: String },

    #[error("[remoteproc.{core}] is invalid: {detail}")]
    RemoteprocInvalidLayout { core: String, detail: String },

    #[error("{window} overlaps {shared} in memory")]
    RemoteprocOverlap { window: String, shared: String },

    #[error("multiple claims on {resource}")]
    ResourceConflict { resource: String },

    #[error("{resource} does not map to a grantable i.MX 93 TRDC block")]
    SecureStageUnmapped { resource: String },

    #[error(
        "{first} and {second} have different owners but share {controller} {memory} block {block}"
    )]
    SecureStageConflict {
        first: String,
        second: String,
        controller: String,
        memory: String,
        block: u16,
    },

    #[error("cannot plan the i.MX 93 secure stage for {resource}: {detail}")]
    SecureStagePlan { resource: String, detail: String },

    #[error("no STM32MP2 RIF entry can give {resource} to {core}: {detail}")]
    RifUnmapped {
        resource: String,
        core: String,
        detail: String,
    },

    #[error("{first} and {second} have different owners but share {unit}")]
    RifConflict {
        first: String,
        second: String,
        unit: String,
    },

    #[error("no i.MX 95/952 System Manager line can give {resource} to LM \"{machine}\": {detail}")]
    SmUnmapped {
        resource: String,
        machine: String,
        detail: String,
    },

    #[error("{resource} is reserved for SCMI")]
    ScmiConflict {
        resource: String,
        agent: String,
        source_configs: Vec<String>,
    },
}
