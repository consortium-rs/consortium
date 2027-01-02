use std::collections::HashMap;

use super::{DoorbellWindow, HardwareDoorbellPeripheral};
use crate::config::VisibleCore;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChipDatabase {
    pub name: String,
    /// The chip's reference manual, or a note that none is published.
    pub trm: String,
    pub ap: String,
    /// Device-tree label of this chip's primary interrupt controller (the GIC):
    /// `intc` on STM32MP2, `gic` on i.MX 9. Emitted as `interrupt-parent = <&…>`
    /// on the register-backed (doorbell) UIO nodes so their GIC SPI resolves —
    /// the STM32MP2 root sets no default interrupt-parent, so a doorbell node at
    /// `/` would otherwise bind with no IRQ.
    pub interrupt_parent: String,
    pub cp: Vec<Coprocessor>,
    /// Linux remoteproc loader contracts keyed by coprocessor name.
    #[serde(default)]
    pub remoteproc: HashMap<String, RemoteprocDatabase>,
    #[serde(default)]
    pub platform: PlatformDatabase,
    pub memory: MemoryDatabase,
    pub peripheral: PeripheralDatabase,
}

/// Resources assigned by the chip's platform firmware.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlatformDatabase {
    #[serde(default)]
    pub scmi: Vec<ScmiAgentRecord>,
    /// TRDC checkers used for firmware-owned resources.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trdc: Vec<TrdcController>,
}

/// A Trusted Resource Domain Controller and its memory block checkers.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrdcController {
    pub name: String,
    pub base: u32,
    pub secure_base: u32,
    pub power_domain: String,
    pub reinitialized_on_resume: bool,
    pub mbcs: Vec<TrdcMbc>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrdcMbc {
    pub index: u8,
    /// GLBAC slots occupied by boot firmware or reserved by hardware.
    pub reserved_glbac: Vec<u8>,
    pub memories: Vec<TrdcMemory>,
}

/// One address window checked by an MBC memory port for a firmware domain.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrdcMemory {
    pub name: String,
    pub port: u8,
    pub did: u8,
    /// Base in the coprocessor's non-secure address space.
    pub base: u32,
    pub block_count: u16,
    pub block_size: u32,
    /// Policy selected for this domain by boot firmware.
    pub boot_glbac: u8,
}

impl TrdcMemory {
    /// Return the inclusive range of blocks touched by a nonempty window
    /// contained wholly in this port. Multiple ports can check the same
    /// address range, such as the OCRAM read and write ports on i.MX 93.
    pub fn blocks_for(&self, start: u32, length: u32) -> Option<std::ops::RangeInclusive<u16>> {
        let last = start.checked_add(length.checked_sub(1)?)?;
        let first_block = start.checked_sub(self.base)?.checked_div(self.block_size)?;
        let last_block = last.checked_sub(self.base)?.checked_div(self.block_size)?;
        (last_block < u32::from(self.block_count)).then_some(first_block as u16..=last_block as u16)
    }
}

/// The SCMI agent and mailbox assigned to a core by platform firmware.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScmiAgentRecord {
    pub agent: String,
    pub core: VisibleCore,
    pub source: Vec<String>,
    pub doorbell: String,
    pub window: DoorbellWindow,
    pub channels: Vec<ScmiChannel>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScmiChannel {
    pub db: u8,
    pub kind: ScmiChannelKind,
    pub completion: Option<ScmiCompletion>,
    /// Base and length as a canonical offset, like a doorbell party's `memory`:
    /// a core adds the chip's peripheral alias for its security world
    /// (non-secure `0x4000_0000` on i.MX 95, so the M7 reaches `0x0461_1000` at
    /// `0x4461_1000`).
    pub shmem: crate::config::MemoryRegion,
    pub check: SmtCheck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScmiChannelKind {
    A2p,
    P2aNotify,
    P2aPriority,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScmiCompletion {
    Doorbell,
    Poll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmtCheck {
    None,
    Crc32,
}

/// Board reservation bounds in TX ring, RX ring and pool order.
/// Lines use the kernel bell numbering (MU register 1 follows four GI lines).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RpmsgBus {
    pub doorbell: String,
    /// The mailbox window this core drives, when it is not the one its doorbell
    /// party lists. Linux's mailbox driver holds the other window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<DoorbellWindow>,
    pub lines: [u8; 2],
    pub windows: [crate::config::MemoryRegion; 3],
}

/// Chip-specific Linux remoteproc loader contract.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RemoteprocDatabase {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpmsg: Option<RpmsgBus>,
    /// Compatible string identifying the remoteproc node in the Linux DTS.
    pub compatible: String,
    /// Section name the deployed ELF loader uses to find the vector table.
    pub vector_section: String,
    /// How the generated `memory.x` relates `FLASH` to the vector window.
    pub vector_placement: VectorPlacement,
    /// Mandatory vector-table subregion at the start of the load image.
    pub vector: RemoteprocVector,
    /// Default code/read-only window.
    pub flash: RemoteprocWindow,
    /// Mandatory remoteproc shared-memory region that owns `.resource_table`.
    pub shmem: RemoteprocRegion,
    /// Default writable window.
    pub ram: RemoteprocWindow,
}

/// How a remote core's generated `memory.x` lays out `FLASH` relative to its
/// vector window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VectorPlacement {
    /// `FLASH` starts at the vector window and spans it plus the flash window,
    /// so `cortex-m-rt` links `.vector_table` at the vector origin; `_stext`
    /// then keeps `.text` inside the flash window. The two windows must be
    /// adjacent. Used by i.MX 9 and STM32MP2 Cortex-M firmware.
    Flash,
    /// `FLASH` is exactly the flash window and the vector window is emitted as
    /// its own region. Requires a linker script that places vectors there.
    Separate,
}

/// The mandatory chip-defined remoteproc shared-memory region.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RemoteprocRegion {
    pub name: String,
    pub read: bool,
    pub write: bool,
    pub execute: bool,
    pub window: RemoteprocWindow,
}

/// Chip-specific mandatory vector-table memory contract.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RemoteprocVector {
    pub name: String,
    pub read: bool,
    pub write: bool,
    pub execute: bool,
    pub window: RemoteprocWindow,
}

/// One recommended default remoteproc firmware window.
///
/// Manifests may override every field. The same origin is used by the firmware
/// linker, ELF validation, and Linux DTS generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RemoteprocWindow {
    pub origin: u64,
    pub length: u64,
    pub reserve: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Coprocessor {
    pub name: String,
    pub count: Option<u8>,
    pub variant: CoprocessorVariant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoprocessorVariant {
    Remote,
    Manager,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MemoryDatabase {
    /// Manual pages documenting the memory map. Empty when the chip's manual is
    /// unpublished or unread.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trm_page: Vec<u32>,
    pub aliases: Vec<MemoryAlias>,
    pub regions: Vec<MemoryRegion>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MemoryAlias {
    pub offset: u32,
    pub secure: bool,
}

/// A memory window shared-memory channels and debug rings may be placed in.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MemoryRegion {
    pub name: String,
    pub r#type: MemoryRegionType,
    pub base: u32,
    pub length: u32,
    /// Cores that may access the window. On a chip whose access control is
    /// owned by a System Manager (i.MX 95), this is what the vendor's reference
    /// configurations grant, not what the bus fabric could reach.
    pub visible: Vec<VisibleCore>,
    /// The firewall that checks accesses to the window on STM32MP2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rif: Option<RifMemory>,
}

/// The STM32MP2 resource isolation unit in front of a memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RifMemory {
    pub unit: RifMemoryUnit,
    /// Instance number: `4` is `RISAB4`, or the LPSRAM's `RISAL` region.
    pub index: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RifMemoryUnit {
    /// Checks each 4 KiB page against a list of cores.
    Risab,
    /// Gives a whole memory to at most two cores, one per subregion.
    Risal,
}

impl MemoryRegion {
    /// Exclusive end address.
    pub const fn end(&self) -> u64 {
        self.base as u64 + self.length as u64
    }

    /// Whether `[base, base + length)` lies entirely inside this window.
    pub const fn contains(&self, base: u32, length: u32) -> bool {
        base >= self.base && base as u64 + length as u64 <= self.end()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryRegionType {
    /// On-chip SRAM. Addresses are canonical offsets; each core reaches the
    /// window through its security world's [`MemoryAlias`].
    Sram,
    /// External DRAM. Addresses are physical and identical for every core:
    /// [`MemoryAlias`] offsets do not apply.
    Dram,
}

impl MemoryRegionType {
    /// Whether a [`MemoryAlias`] offset is added to addresses in this window.
    pub const fn aliased(self) -> bool {
        matches!(self, Self::Sram)
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PeripheralDatabase {
    pub aliases: Vec<PeripheralAlias>,
    pub doorbells: Vec<HardwareDoorbellPeripheral>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PeripheralAlias {
    pub address: u32,
    pub secure: bool,
}
