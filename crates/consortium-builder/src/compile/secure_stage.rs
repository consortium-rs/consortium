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

//! Checks on a linked firmware image that carries the i.MX 93 secure stage.
//!
//! The boot layout: the stage opens the boot section at the boot address, user
//! code's vector table sits at the moved origin, and nothing but the stage loads
//! into the blocks that stay secure. The CMSE side: the only non-secure-callable
//! memory is the veneers', and the secure stack limit is the stack's base. Both are
//! read from what the stage programs, its `__s_sau` table and the `MSPLIM` write in
//! `__s_reset`, so they hold for the image rather than for the linker script.
//!
//! The stage closes its RAM to Linux, and TRDC keeps it closed across a stop and
//! start. Linux's loader zeroes the memory of a segment that has no contents, so the
//! next start would write to a closed block. [`unload_ram`] takes that segment out of
//! the deployed image, and [`check`] refuses an image that still has one.

use std::ops::Range;

use consortium_cfg::analysis::memory_layout::{RemoteprocMemoryLayout, RemoteprocNamedRegion};
use object::read::elf::{ElfFile32, ProgramHeader};
use object::{Endianness, Object, ObjectSection, ObjectSymbol, SectionFlags, elf};

const NSC: &str = ".nsc";
const ENTRY_PREFIX: &str = "__pmi_cmse_";
/// `SG`, then a `B.W` to the body.
const VENEER_BYTES: usize = 8;
const SG: [u8; 4] = [0x7f, 0xe9, 0x7f, 0xe9];
const SAU_RBAR: u32 = 0xe000_eddc;
const SAU_RLAR: u32 = 0xe000_ede0;
/// `RLAR.ENABLE | RLAR.NSC`.
const RLAR_NSC: u32 = 0b11;
const SAU_GRANULE: u64 = 32;
/// `msr MSPLIM, r0`
const MSR_MSPLIM_R0: [u8; 4] = [0x80, 0xf3, 0x0a, 0x88];

/// Turns the stage's RAM segment into `PT_NULL`, which loaders skip. The stage zeroes
/// its own state at reset. A segment with contents, or with a section that is not the
/// stage's, is left for [`check`] to refuse.
pub(super) fn unload_ram(bytes: &mut [u8], layout: &RemoteprocMemoryLayout) -> Result<(), String> {
    /// The size of an ELF32 program header, whose first word is `p_type`.
    const HEADER: usize = 32;
    let region = stage_region(layout, "S_RAM")?;
    let ram = window(region);
    let image = Image::parse(bytes)?;
    let endian = image.file.endian();
    let table = image.file.elf_header().e_phoff.get(endian) as usize;
    let unloaded: Vec<usize> = image
        .file
        .elf_program_headers()
        .iter()
        .enumerate()
        .filter(|(_, segment)| {
            let size = u64::from(segment.p_memsz(endian));
            let run = u64::from(segment.p_vaddr(endian));
            let inside = |start: u32| {
                let start = u64::from(start);
                ram.start <= start && start + size <= ram.end
            };
            segment.p_type(endian) == elf::PT_LOAD
                && size != 0
                && segment.p_filesz(endian) == 0
                && inside(segment.p_vaddr(endian))
                && inside(segment.p_paddr(endian))
                && image.intruder(&(run..run + size), region).is_none()
        })
        .map(|(index, _)| table + index * HEADER)
        .collect();
    for at in unloaded {
        // `PT_NULL` is zero in either byte order.
        bytes[at..at + 4].fill(0);
    }
    Ok(())
}

/// Checks `bytes`, a firmware ELF whose `layout` has a secure stage.
pub(super) fn check(bytes: &[u8], layout: &RemoteprocMemoryLayout) -> Result<(), String> {
    let image = Image::parse(bytes)?;
    let code = stage_region(layout, "S_CODE")?;
    let ram = stage_region(layout, "S_RAM")?;
    let code_window = window(code);

    let boot = image.section(&layout.vector_section)?;
    if boot.start != code_window.start {
        return Err(format!(
            "'{}' starts at {:#x}, but the core boots from {:#x}",
            layout.vector_section, boot.start, code_window.start
        ));
    }
    let nsc = image.section(NSC)?;
    if boot.end > nsc.start || nsc.end > code_window.end {
        return Err(format!(
            "'{}' ({boot:#x?}) and '{NSC}' ({nsc:#x?}) do not fit in the stage's blocks ({code_window:#x?})",
            layout.vector_section
        ));
    }
    let vectors = image.section(".vector_table")?;
    if vectors.start != layout.vector.window.origin {
        return Err(format!(
            "'.vector_table' starts at {:#x}, but the secure stage hands over to {:#x}",
            vectors.start, layout.vector.window.origin
        ));
    }
    image.check_stage_blocks(&[code, ram])?;
    image.check_startup_ranges(&[code, ram])?;
    image.check_nsc(&nsc)?;
    image.check_stack(&boot, &window(ram))
}

fn stage_region<'a>(
    layout: &'a RemoteprocMemoryLayout,
    name: &str,
) -> Result<&'a RemoteprocNamedRegion, String> {
    layout
        .regions
        .iter()
        .find(|region| region.name == name)
        .ok_or_else(|| format!("the secure-stage layout has no '{name}' region"))
}

fn window(region: &RemoteprocNamedRegion) -> Range<u64> {
    region.window.origin..region.window.origin + region.window.length
}

fn overlap(a: &Range<u64>, b: &Range<u64>) -> bool {
    a.start < b.end && b.start < a.end
}

struct Image<'a> {
    file: ElfFile32<'a, Endianness>,
}

impl<'a> Image<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, String> {
        let file = ElfFile32::parse(bytes).map_err(|error| error.to_string())?;
        Ok(Self { file })
    }

    fn section(&self, name: &str) -> Result<Range<u64>, String> {
        self.file
            .section_by_name(name)
            .filter(|section| section.size() > 0)
            .map(|section| section.address()..section.address() + section.size())
            .ok_or_else(|| format!("the secure stage links no '{name}' section"))
    }

    /// A symbol's address, with a function's Thumb bit cleared, and its size.
    fn symbol(&self, name: &str) -> Result<(u64, u64), String> {
        self.file
            .symbols()
            .find(|symbol| symbol.is_definition() && symbol.name() == Ok(name))
            .map(|symbol| (symbol.address() & !1, symbol.size()))
            .ok_or_else(|| format!("no symbol '{name}'; the secure-stage checks need the symbols"))
    }

    fn bytes(&self, address: u64, len: u64) -> Result<&'a [u8], String> {
        self.file
            .sections()
            .filter(loaded)
            .find_map(|section| section.data_range(address, len).ok().flatten())
            .ok_or_else(|| format!("no section holds {len} bytes at {address:#x}"))
    }

    fn word(&self, address: u64) -> Result<u32, String> {
        let bytes = self.bytes(address, 4)?;
        Ok(u32::from_le_bytes(bytes.try_into().expect("four bytes")))
    }

    /// What a segment that runs at `run` holds besides the stage's sections in `region`.
    fn intruder(&self, run: &Range<u64>, region: &RemoteprocNamedRegion) -> Option<String> {
        let owned = |name: &str| region.sections.iter().any(|s| s.output == name);
        let mut sections = self
            .file
            .sections()
            .filter(|section| {
                let at = section.address()..section.address() + section.size();
                loaded(section) && overlap(&at, run)
            })
            .map(|section| section.name().unwrap_or("?").to_owned())
            .peekable();
        match sections.peek() {
            Some(_) => sections.find(|name| !owned(name)),
            None => Some("an unnamed segment".to_owned()),
        }
    }

    /// Only the stage's own sections may load into the blocks that stay secure.
    /// Both addresses count: remoteproc writes a segment at its physical address.
    fn check_stage_blocks(&self, regions: &[&RemoteprocNamedRegion]) -> Result<(), String> {
        let endian = self.file.endian();
        for segment in self.file.elf_program_headers() {
            let size = u64::from(segment.p_memsz(endian));
            if segment.p_type(endian) != elf::PT_LOAD || size == 0 {
                continue;
            }
            let start = u64::from(segment.p_vaddr(endian));
            let run = start..start + size;
            let start = u64::from(segment.p_paddr(endian));
            let load = start..start + size;
            for region in regions {
                let blocks = window(region);
                if !overlap(&run, &blocks) && !overlap(&load, &blocks) {
                    continue;
                }
                if let Some(name) = self.intruder(&run, region) {
                    return Err(format!(
                        "{name} (runs at {:#x}, loads at {:#x}) falls in '{}', which stays secure",
                        run.start, load.start, region.name
                    ));
                }
                if region.attributes.write {
                    return Err(format!(
                        "a segment at {:#x} would make Linux write to '{}', which the secure \
                         stage closes to it",
                        load.start, region.name
                    ));
                }
            }
        }
        Ok(())
    }

    /// The ranges cortex-m-rt's `Reset` writes before `main`, `.bss` zeroed from
    /// `__sbss` to `__ebss` and `.data` copied from `__sdata` to `__edata`, run
    /// forwards and stay out of the stage's blocks. A section inserted into the
    /// linker script between `.bss` and `__ebss = .;` moves `__ebss` into the
    /// stage's RAM, and the zeroing loop then runs to the end of the address space.
    /// An image without these symbols (not cortex-m-rt) is not checked.
    fn check_startup_ranges(&self, regions: &[&RemoteprocNamedRegion]) -> Result<(), String> {
        for (start, end) in [("__sbss", "__ebss"), ("__sdata", "__edata")] {
            let (Ok((from, _)), Ok((to, _))) = (self.symbol(start), self.symbol(end)) else {
                continue;
            };
            if to < from {
                return Err(format!(
                    "{start}..{end} runs backwards ({from:#x}..{to:#x}): a section inserted \
                     before `{end} = .;` moved it, and `Reset` would write past the end of RAM"
                ));
            }
            let range = from..to;
            if let Some(region) = regions
                .iter()
                .find(|region| overlap(&range, &window(region)))
            {
                return Err(format!(
                    "{start}..{end} ({from:#x}..{to:#x}) reaches '{}', which stays secure",
                    region.name
                ));
            }
        }
        Ok(())
    }

    /// The memory non-secure code can call is exactly the veneers.
    fn check_nsc(&self, nsc: &Range<u64>) -> Result<(), String> {
        if !nsc.start.is_multiple_of(SAU_GRANULE) || !nsc.end.is_multiple_of(SAU_GRANULE) {
            return Err(format!("'{NSC}' ({nsc:#x?}) is not 32-byte aligned"));
        }
        let regions = self.nsc_regions()?;
        if regions != [nsc.clone()] {
            return Err(format!(
                "the SAU table makes {regions:#x?} non-secure-callable, not '{NSC}' ({nsc:#x?})"
            ));
        }

        let mut entries = Vec::new();
        for symbol in self.file.symbols().filter(|symbol| symbol.is_definition()) {
            let name = symbol.name().unwrap_or_default();
            if !name.starts_with(ENTRY_PREFIX) {
                continue;
            }
            let address = symbol.address() & !1;
            if !nsc.contains(&address) {
                return Err(format!(
                    "entry point {name} is at {address:#x}, outside '{NSC}' ({nsc:#x?})"
                ));
            }
            entries.push(address);
        }
        if entries.is_empty() {
            return Err(format!("no '{ENTRY_PREFIX}*' entry point in '{NSC}'"));
        }
        let veneers = self.bytes(nsc.start, nsc.end - nsc.start)?;
        for (address, veneer) in (nsc.start..)
            .step_by(VENEER_BYTES)
            .zip(veneers.chunks(VENEER_BYTES))
        {
            let entry = entries.contains(&address);
            if entry != veneer.starts_with(&SG) || !entry && veneer.iter().any(|byte| *byte != 0) {
                return Err(format!(
                    "'{NSC}' holds something other than an entry-point veneer at {address:#x}"
                ));
            }
        }
        if let Some(stray) = entries.iter().find(|at| !at.is_multiple_of(8)) {
            return Err(format!("entry point at {stray:#x} is not on a veneer slot"));
        }
        Ok(())
    }

    /// The non-secure-callable regions `__s_sau` programs. The table is a count,
    /// then `{address, clear, set}` writes, with each region's `RBAR` before its
    /// `RLAR`.
    fn nsc_regions(&self) -> Result<Vec<Range<u64>>, String> {
        let (table, _) = self.symbol("__s_sau")?;
        let mut base = 0;
        let mut regions = Vec::new();
        for op in 0..u64::from(self.word(table)?) {
            let op = table + 4 + 12 * op;
            let set = self.word(op + 8)?;
            match self.word(op)? {
                SAU_RBAR => base = u64::from(set),
                SAU_RLAR if set & RLAR_NSC == RLAR_NSC => {
                    regions.push(base..u64::from(set & !0x1f) + SAU_GRANULE);
                }
                _ => {}
            }
        }
        Ok(regions)
    }

    /// The stack `__s_vectors` names is in the stage's RAM, and the reset routine
    /// sets `MSPLIM` to the end of the service state beneath it.
    fn check_stack(&self, boot: &Range<u64>, ram: &Range<u64>) -> Result<(), String> {
        let base = match self.section(".s_state") {
            Ok(state) => state.end.next_multiple_of(8),
            // A stage with no clock claims keeps no state.
            Err(_) => ram.start,
        };
        let top = u64::from(self.word(boot.start)?);
        if top <= base || top > ram.end {
            return Err(format!(
                "the secure stack {base:#x}..{top:#x} is not in the stage's RAM ({ram:#x?})"
            ));
        }
        let limit = u64::from(self.stack_limit()?);
        if limit != base {
            return Err(format!(
                "the secure stage sets MSPLIM to {limit:#x}, but its stack's base is {base:#x}"
            ));
        }
        Ok(())
    }

    /// The literal that `ldr r0, =limit; msr MSPLIM, r0` loads in `__s_reset`.
    fn stack_limit(&self) -> Result<u32, String> {
        const MISSING: &str = "'__s_reset' does not load MSPLIM from a literal";
        let (reset, size) = self.symbol("__s_reset")?;
        let code = self.bytes(reset, size)?;
        let at = code
            .chunks_exact(2)
            .zip(code.chunks_exact(2).skip(1))
            .position(|(first, second)| [first, second].concat() == MSR_MSPLIM_R0)
            .ok_or(MISSING)?
            * 2;
        let half = |offset: usize| {
            let bytes = code.get(offset..offset + 2)?;
            Some(u16::from_le_bytes([bytes[0], bytes[1]]))
        };
        let literal = |offset: usize, imm: u16| ((reset + offset as u64 + 4) & !3) + u64::from(imm);
        // LDR (literal) into r0: T1 is one halfword, T2 is two.
        let narrow = at.checked_sub(2).and_then(|pc| {
            let first = half(pc)?;
            (first & 0xff00 == 0x4800).then(|| literal(pc, (first & 0xff) * 4))
        });
        let wide = at.checked_sub(4).and_then(|pc| {
            let (first, second) = (half(pc)?, half(pc + 2)?);
            (first == 0xf8df && second & 0xf000 == 0).then(|| literal(pc, second))
        });
        self.word(wide.or(narrow).ok_or(MISSING)?)
    }
}

/// Whether a section occupies memory in the running image.
fn loaded<'a>(section: &impl ObjectSection<'a>) -> bool {
    matches!(
        section.flags(),
        SectionFlags::Elf { sh_flags, .. } if sh_flags.0 & elf::SHF_ALLOC.0 != 0
    ) && section.size() > 0
}

#[cfg(test)]
mod tests;
