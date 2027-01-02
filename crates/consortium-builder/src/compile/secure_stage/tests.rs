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

//! Each test breaks one property of a minimal image with the layout
//! `consortium-cfg` generates for the i.MX 93 melt-pot manifest.

use std::process::Command;

use super::*;
use crate::compile::firmware::objcopy_firmware;

const MANIFEST: &str = include_str!("../../../../../examples/imx93/hil/bringup/Consortium.toml");

const BOOT: u32 = 0x0ffe_0000;
const RESET: u32 = BOOT + 0x40;
const SAU: u32 = BOOT + 0x80;
const NSC_AT: u32 = 0x0ffe_1fe0;
const USER: u32 = 0x0ffe_2000;
const STATE: u32 = 0x2000_0000;
const STACK_TOP: u32 = 0x2000_1000;
const RAM: u32 = 0x2000_3000;

fn layout() -> RemoteprocMemoryLayout {
    let frozen = crate::pipeline::compile_manifest(MANIFEST).expect("melt-pot manifest");
    let layouts = &frozen.analyses().expect("analyses").linux.memory.remoteproc;
    let layout = layouts.values().next().expect("CM33 layout").clone();
    assert!(layout.secure_stage);
    assert_eq!(layout.vector_section, ".interrupts");
    layout
}

#[derive(Clone)]
struct Section {
    name: &'static str,
    address: u32,
    load: u32,
    data: Vec<u8>,
    /// Bytes of a `NOBITS` section; `data` is then empty.
    reserve: u32,
}

impl Section {
    fn new(name: &'static str, address: u32, data: Vec<u8>) -> Self {
        Self {
            name,
            address,
            load: address,
            data,
            reserve: 0,
        }
    }

    fn size(&self) -> u32 {
        self.reserve.max(self.data.len() as u32)
    }
}

/// An ELF32 executable: one `PT_LOAD` per section, and absolute symbols.
#[derive(Clone)]
struct Fixture {
    sections: Vec<Section>,
    symbols: Vec<(&'static str, u32, u32)>,
}

impl Fixture {
    fn secure() -> Self {
        let mut boot = vec![0; 0x200];
        let mut put = |at: u32, bytes: &[u8]| {
            let at = (at - BOOT) as usize;
            boot[at..at + bytes.len()].copy_from_slice(bytes);
        };
        put(BOOT, &STACK_TOP.to_le_bytes());
        put(BOOT + 4, &(RESET | 1).to_le_bytes());
        // ldr r0, [pc, #8]; msr MSPLIM, r0; b .; nop; .word limit
        put(RESET, &[0x02, 0x48]);
        put(RESET + 2, &MSR_MSPLIM_R0);
        put(RESET + 12, &(STATE + 0x18).to_le_bytes());
        let sau = [
            [0xe000_edd8, u32::MAX, 0],
            [SAU_RBAR, u32::MAX, USER],
            [SAU_RLAR, u32::MAX, 0x0fff_ffe1],
            [0xe000_edd8, u32::MAX, 1],
            [SAU_RBAR, u32::MAX, NSC_AT],
            [SAU_RLAR, u32::MAX, NSC_AT | RLAR_NSC],
        ];
        put(SAU, &(sau.len() as u32).to_le_bytes());
        let words: Vec<u8> = sau.concat().iter().flat_map(|w| w.to_le_bytes()).collect();
        put(SAU + 4, &words);

        let mut nsc = [SG, [0xfe, 0xf7, 0x2c, 0xb8]].concat().repeat(3);
        nsc.resize(32, 0);
        let mut state = Section::new(".s_state", STATE, Vec::new());
        state.reserve = 0x18;
        let mut data = Section::new(".data", RAM, vec![1; 16]);
        data.load = USER + 0x2000;
        Self {
            sections: vec![
                Section::new(".vector_table", USER, vec![0; 0x100]),
                Section::new(".text", USER + 0x1000, vec![0; 0x100]),
                Section::new(".resource_table", 0x2001_e000, vec![0; 0x8c]),
                Section::new(".interrupts", BOOT, boot),
                Section::new(NSC, NSC_AT, nsc),
                data,
                state,
            ],
            symbols: vec![
                ("__s_reset", RESET | 1, 0x20),
                ("__s_sau", SAU, 0),
                ("__pmi_cmse_version", NSC_AT | 1, 8),
                ("__pmi_cmse_clock_enable", (NSC_AT + 8) | 1, 8),
                ("__pmi_cmse_clock_disable", (NSC_AT + 16) | 1, 8),
            ],
        }
    }

    fn section(&mut self, name: &str) -> &mut Section {
        self.sections.iter_mut().find(|s| s.name == name).unwrap()
    }

    fn remove(&mut self, name: &str) {
        self.sections.retain(|s| s.name != name);
    }

    fn put(&mut self, address: u32, word: u32) {
        let boot = self.section(".interrupts");
        let at = (address - BOOT) as usize;
        boot.data[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }

    fn elf(&self) -> Vec<u8> {
        fn words(out: &mut Vec<u8>, words: &[u32]) {
            out.extend(words.iter().flat_map(|word| word.to_le_bytes()));
        }
        fn string(table: &mut Vec<u8>, name: &str) -> u32 {
            let at = table.len() as u32;
            table.extend(name.bytes().chain([0]));
            at
        }
        let count = self.sections.len() as u32;
        let mut body = Vec::new();
        let body_at = 52 + 32 * count;
        let (mut segments, mut headers, mut names) = (Vec::new(), vec![0; 40], vec![0]);
        for s in &self.sections {
            let offset = body_at + body.len() as u32;
            body.extend(&s.data);
            body.resize(body.len().next_multiple_of(4), 0);
            let filled = s.data.len() as u32;
            let flags = elf::PF_R.0 | elf::PF_X.0;
            let segment = [1, offset, s.address, s.load, filled, s.size(), flags, 4];
            words(&mut segments, &segment);
            let kind = if s.data.is_empty() { 8 } else { 1 };
            let name = string(&mut names, s.name);
            let header = [name, kind, 2, s.address, offset, s.size(), 0, 0, 4, 0];
            words(&mut headers, &header);
        }
        let (mut symbols, mut strings) = (vec![0; 16], vec![0]);
        for &(name, value, size) in &self.symbols {
            // `STB_GLOBAL | STT_FUNC`, in section 1.
            let name = string(&mut strings, name);
            words(&mut symbols, &[name, value, size, 0x0001_0012]);
        }
        let mut table = |name, kind, link, align, size, data: &[u8]| {
            let offset = body_at + body.len() as u32;
            body.extend(data);
            body.resize(body.len().next_multiple_of(4), 0);
            let info = u32::from(kind == 2);
            let length = data.len() as u32;
            words(
                &mut headers,
                &[name, kind, 0, 0, offset, length, link, info, align, size],
            );
        };
        let symtab = string(&mut names, ".symtab");
        let strtab = string(&mut names, ".strtab");
        let shstrtab = string(&mut names, ".shstrtab");
        table(symtab, 2, count + 2, 4, 16, &symbols);
        table(strtab, 3, 0, 1, 0, &strings);
        let names = names.clone();
        table(shstrtab, 3, 0, 1, 0, &names);

        let mut out = b"\x7fELF\x01\x01\x01\0\0\0\0\0\0\0\0\0".to_vec();
        let headers_at = body_at + body.len() as u32;
        // ET_EXEC, EM_ARM; then version, entry, phoff, shoff, EABI5 flags.
        words(
            &mut out,
            &[0x0028_0002, 1, USER, 52, headers_at, 0x0500_0000],
        );
        for half in [52, 32, count, 40, count + 4, count + 3] {
            out.extend((half as u16).to_le_bytes());
        }
        out.extend(segments);
        out.extend(body);
        out.extend(headers);
        out
    }

    /// What the builder does to an image after objcopy.
    fn check(&self) -> Result<(), String> {
        let (mut bytes, layout) = (self.elf(), layout());
        unload_ram(&mut bytes, &layout)?;
        check(&bytes, &layout)
    }

    #[track_caller]
    fn fails(&self, expected: &str) {
        let error = self.check().expect_err("the check must fail");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn accepts_the_generated_layout() {
    Fixture::secure().check().unwrap();
}

/// The stage's RAM is closed to Linux when the next start loads the image.
#[test]
fn linux_does_not_load_the_secure_ram() {
    let image = Fixture::secure();
    let before = image.elf();
    let error = check(&before, &layout()).unwrap_err();
    assert!(
        error.contains("a segment at 0x20000000 would make Linux write to 'S_RAM'"),
        "{error}"
    );

    // Only that segment's type changes.
    let mut after = before.clone();
    unload_ram(&mut after, &layout()).unwrap();
    let index = image.sections.iter().position(|s| s.name == ".s_state");
    let header = 52 + 32 * index.unwrap();
    assert_eq!(before[header], 1);
    let mut expected = before;
    expected[header] = 0;
    assert_eq!(after, expected);

    // Contents are not dropped: the stage would not restore them.
    let mut image = Fixture::secure();
    let state = image.section(".s_state");
    (state.data, state.reserve) = (vec![1; 0x18], 0);
    image.fails("would make Linux write to 'S_RAM'");
}

/// A section that the linker script puts beside the stage's own, such as `.uninit`, is
/// not a part of it. It has no contents either, so only its name tells them apart.
#[test]
fn only_the_stage_reserves_secure_ram() {
    let mut image = Fixture::secure();
    let mut uninit = Section::new(".uninit", STATE + 0x100, Vec::new());
    uninit.reserve = 0x10;
    image.sections.push(uninit);
    image.fails(".uninit (runs at 0x20000100, loads at 0x20000100) falls in 'S_RAM'");

    // In one segment with the stage's state.
    let mut image = Fixture::secure();
    image.section(".s_state").reserve = 0x110;
    let mut uninit = Section::new(".uninit", STATE + 0x100, Vec::new());
    uninit.reserve = 0x10;
    image.sections.push(uninit);
    let mut bytes = image.elf();
    // Only the first segment loads, and it covers both sections.
    bytes[52 + 32 * (image.sections.len() - 1)] = 0;
    unload_ram(&mut bytes, &layout()).unwrap();
    let error = check(&bytes, &layout()).unwrap_err();
    assert!(error.contains(".uninit (runs at 0x20000000"), "{error}");
}

#[test]
fn boot_section_starts_at_the_boot_address() {
    let mut image = Fixture::secure();
    image.section(".interrupts").address += 0x80;
    image.fails("but the core boots from 0xffe0000");

    let mut image = Fixture::secure();
    image.remove(".interrupts");
    image.fails("the secure stage links no '.interrupts' section");
}

#[test]
fn boot_section_fits_below_the_veneers() {
    let mut image = Fixture::secure();
    image.section(".interrupts").data.resize(0x1ff0, 0);
    image.fails("do not fit in the stage's blocks");

    let mut image = Fixture::secure();
    image.section(NSC).address = USER;
    image.fails("do not fit in the stage's blocks");
}

#[test]
fn user_vectors_start_at_the_moved_origin() {
    let mut image = Fixture::secure();
    image.section(".vector_table").address += 0x400;
    image.fails("but the secure stage hands over to 0xffe2000");
}

#[test]
fn user_code_stays_out_of_the_secure_blocks() {
    let mut image = Fixture::secure();
    image.section(".text").address = BOOT + 0x1000;
    image.fails(".text (runs at 0xffe1000, loads at 0xffe3000) falls in 'S_CODE'");

    let mut image = Fixture::secure();
    image.section(".data").address = STATE + 0x800;
    image.fails("falls in 'S_RAM'");
}

/// remoteproc copies to the physical address, so the run address is not enough.
#[test]
fn user_data_does_not_load_into_the_secure_blocks() {
    let mut image = Fixture::secure();
    image.section(".data").load = BOOT + 0x1000;
    image.fails(".data (runs at 0x20003000, loads at 0xffe1000) falls in 'S_CODE'");
}

/// cortex-m-rt's `Reset` zeroes `__sbss..__ebss`. With `.s_state` inserted after
/// `.bss`, `__ebss` became the end of `.s_state` in `S_RAM`, below `__sbss`, and the
/// FRDM-IMX93 bus-faulted in that loop (2026-12-21).
#[test]
fn startup_ranges_run_forwards_outside_the_stage() {
    let mut image = Fixture::secure();
    image.symbols.push(("__sbss", RAM + 0x10, 0));
    image.symbols.push(("__ebss", RAM + 0x20, 0));
    image.check().unwrap();

    let mut image = Fixture::secure();
    image.symbols.push(("__sbss", RAM + 0x10, 0));
    image.symbols.push(("__ebss", STATE + 0x18, 0));
    image.fails("__sbss..__ebss runs backwards (0x20003010..0x20000018)");

    let mut image = Fixture::secure();
    image.symbols.push(("__sdata", STATE, 0));
    image.symbols.push(("__edata", RAM, 0));
    image.fails("__sdata..__edata (0x20000000..0x20003000) reaches 'S_RAM'");
}

#[test]
fn nsc_region_is_aligned() {
    let mut image = Fixture::secure();
    let nsc = image.section(NSC);
    nsc.address -= 16;
    nsc.load -= 16;
    image.fails("is not 32-byte aligned");
}

#[test]
fn sau_makes_only_the_veneers_callable() {
    // The region's base 32 bytes early, over the stage's own code.
    let mut image = Fixture::secure();
    image.put(SAU + 4 + 4 * 12 + 8, NSC_AT - 32);
    image.fails("non-secure-callable, not '.nsc'");

    // User code's region turned non-secure-callable as well.
    let mut image = Fixture::secure();
    image.put(SAU + 4 + 2 * 12 + 8, 0x0fff_ffe3);
    image.fails("non-secure-callable, not '.nsc'");
}

#[test]
fn nsc_region_holds_only_veneers() {
    let mut image = Fixture::secure();
    image.section(NSC).data[28] = 1;
    image.fails("something other than an entry-point veneer at 0xffe1ff8");

    // An `SG` no entry point names.
    let mut image = Fixture::secure();
    image.symbols.pop();
    image.fails("something other than an entry-point veneer at 0xffe1ff0");

    // An entry point with no `SG`.
    let mut image = Fixture::secure();
    image.section(NSC).data[8] = 0;
    image.fails("something other than an entry-point veneer at 0xffe1fe8");
}

#[test]
fn entry_points_resolve_into_the_nsc_region() {
    let mut image = Fixture::secure();
    image
        .symbols
        .push(("__pmi_cmse_pad_claim", USER + 0x1001, 8));
    image.fails("entry point __pmi_cmse_pad_claim is at 0xffe3000, outside '.nsc'");
}

#[test]
fn stack_limit_is_the_stack_base() {
    let mut image = Fixture::secure();
    image.put(RESET + 12, STATE);
    image.fails("sets MSPLIM to 0x20000000, but its stack's base is 0x20000018");

    let mut image = Fixture::secure();
    image.put(RESET + 2, 0);
    image.fails("does not load MSPLIM from a literal");

    let mut image = Fixture::secure();
    image.put(BOOT, RAM);
    image.fails("is not in the stage's RAM");
}

#[test]
fn stripped_images_are_refused() {
    let mut image = Fixture::secure();
    image.symbols.clear();
    image.fails("the secure-stage checks need the symbols");
}

/// Runs the real post-processing, where the Arm objcopy is installed.
async fn post_process(
    name: &str,
    image: &Fixture,
    layout: &RemoteprocMemoryLayout,
) -> Option<Result<Vec<String>, String>> {
    if Command::new("arm-none-eabi-objcopy")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipped: no arm-none-eabi-objcopy");
        return None;
    }
    let dir = std::env::temp_dir().join(format!("consortium-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, dest) = (dir.join("firmware"), dir.join("firmware.elf"));
    std::fs::write(&src, image.elf()).unwrap();
    let result = objcopy_firmware(&src, &dest, Some(layout), true, None).await;
    let sections = result.map_err(|error| error.to_string()).map(|()| {
        let bytes = std::fs::read(&dest).unwrap();
        let file = object::File::parse(bytes.as_slice()).unwrap();
        if layout.secure_stage {
            use object::ObjectSegment;
            assert!(file.segments().all(|s| s.address() != u64::from(STATE)));
        }
        file.sections()
            .map(|section| section.name().unwrap().to_owned())
            .collect()
    });
    std::fs::remove_dir_all(&dir).unwrap();
    Some(sections)
}

#[tokio::test]
async fn a_linked_boot_section_keeps_the_vector_table_name() {
    let image = Fixture::secure();
    let Some(sections) = post_process("stage", &image, &layout()).await else {
        return;
    };
    let sections = sections.unwrap();
    for name in [".interrupts", ".vector_table"] {
        assert_eq!(sections.iter().filter(|s| *s == name).count(), 1, "{name}");
    }

    // The checks run on the deployed image, not only when called directly.
    let mut image = image;
    image.put(RESET + 12, STATE);
    let error = post_process("stage-bad", &image, &layout()).await.unwrap();
    assert!(error.unwrap_err().contains("sets MSPLIM to"));
}

#[tokio::test]
async fn without_a_boot_section_the_vector_table_is_renamed() {
    let mut image = Fixture::secure();
    for name in [".interrupts", NSC, ".s_state"] {
        image.remove(name);
    }
    let mut plain = layout();
    plain.secure_stage = false;
    let Some(sections) = post_process("plain", &image, &plain).await else {
        return;
    };
    let sections = sections.unwrap();
    assert!(sections.iter().any(|s| s == ".interrupts"));
    assert!(!sections.iter().any(|s| s == ".vector_table"));

    // With the stage configured, a firmware that does not link it is refused: its
    // vector table would be renamed into the boot section, above the boot address.
    let error = post_process("missing", &image, &layout()).await.unwrap();
    assert!(error.unwrap_err().contains("but the core boots from"));
}
