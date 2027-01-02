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

//! CMSE entry and exit encoding, checked on a linked CM33 image.
//!
//! `tests/fixture` links `stage!` for `thumbv8m.main-none-eabihf` (a target the
//! repository's toolchain file installs). These checks read the result with
//! `object`: every entry point is an `SG; B.W` veneer in `.nsc` that reaches its
//! `__acle_se_` body, every `bxns lr` follows the fixed clearing sequence, and no
//! secure function contains a floating-point or coprocessor instruction.

use std::{path::Path, process::Command, sync::OnceLock};

use object::{Object, ObjectSection, ObjectSymbol, SymbolKind};

const TARGET: &str = "thumbv8m.main-none-eabihf";
const ENTRY_POINTS: [&str; 4] = [
    "__pmi_cmse_version",
    "__pmi_cmse_clock_enable",
    "__pmi_cmse_clock_disable",
    "__pmi_cmse_pad_claim",
];
const SG: [u8; 4] = [0x7f, 0xe9, 0x7f, 0xe9];
/// `msr PRIMASK, r11; pop.w {r4-r12, lr}; movs r1, #0; mov r2, r1; mov r3, r1;
/// mov r12, r1; msr APSR_nzcvqg, r1; bxns lr`.
const EXIT: [u16; 11] = [
    0xf38b, 0x8810, 0xe8bd, 0x5ff0, 0x2100, 0x460a, 0x460b, 0x468c, 0xf381, 0x8c00, 0x4774,
];
const BXNS_LR: u16 = 0x4774;

fn image() -> &'static [u8] {
    static IMAGE: OnceLock<Vec<u8>> = OnceLock::new();
    IMAGE.get_or_init(|| {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixture");
        let target_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cmse-fixture");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = Command::new(cargo)
            .args(["build", "--release", "--target", TARGET, "--manifest-path"])
            .arg(fixture.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(&target_dir)
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .status()
            .expect("run cargo for the fixture");
        assert!(status.success(), "the CM33 fixture failed to build");
        std::fs::read(
            target_dir
                .join(TARGET)
                .join("release/consortium-pmi-cmse-fixture"),
        )
        .expect("read the fixture ELF")
    })
}

struct Image<'a> {
    file: object::File<'a>,
}

impl<'a> Image<'a> {
    fn load() -> Self {
        Self {
            file: object::File::parse(image()).expect("parse the fixture ELF"),
        }
    }

    /// The symbol's address with the Thumb bit cleared, and its size.
    fn symbol(&self, name: &str) -> (u64, u64) {
        let symbol = self
            .file
            .symbols()
            .find(|symbol| symbol.name() == Ok(name))
            .unwrap_or_else(|| panic!("{name} is not in the fixture"));
        (symbol.address() & !1, symbol.size())
    }

    fn section(&self, name: &str) -> object::Section<'a, '_> {
        self.file
            .section_by_name(name)
            .unwrap_or_else(|| panic!("{name} is not in the fixture"))
    }

    fn bytes(&self, address: u64, len: u64) -> &'a [u8] {
        for section in self.file.sections() {
            let start = section.address();
            if (start..start + section.size()).contains(&address) {
                let data = section.data().expect("section data");
                let offset = (address - start) as usize;
                return &data[offset..offset + len as usize];
            }
        }
        panic!("{address:#x} is in no section");
    }

    /// Function symbols in the secure output sections.
    fn secure_functions(&self) -> Vec<(String, u64, u64)> {
        let secure = [".interrupts", ".nsc"].map(|name| self.section(name).index());
        self.file
            .symbols()
            .filter(|symbol| {
                symbol.kind() == SymbolKind::Text
                    && secure.contains(&symbol.section_index().unwrap())
            })
            .map(|symbol| {
                (
                    symbol.name().unwrap().to_owned(),
                    symbol.address() & !1,
                    symbol.size(),
                )
            })
            .collect()
    }
}

fn halfwords(bytes: &[u8]) -> Vec<u16> {
    bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

/// Thumb instructions as `(offset, first halfword, second halfword)`.
fn instructions(bytes: &[u8]) -> Vec<(usize, u16, Option<u16>)> {
    let words = halfwords(bytes);
    let mut out = Vec::new();
    let mut index = 0;
    while index < words.len() {
        let first = words[index];
        if matches!(first >> 11, 0b11101..=0b11111) {
            out.push((2 * index, first, words.get(index + 1).copied()));
            index += 2;
        } else {
            out.push((2 * index, first, None));
            index += 1;
        }
    }
    out
}

/// The target of a `B.W` (T4) at `address`.
fn branch_target(address: u64, first: u16, second: u16) -> Option<u64> {
    if first >> 11 != 0b11110 || second & 0xd000 != 0x9000 {
        return None;
    }
    let s = u32::from(first >> 10 & 1);
    let j1 = u32::from(second >> 13 & 1);
    let j2 = u32::from(second >> 11 & 1);
    let i1 = !(j1 ^ s) & 1;
    let i2 = !(j2 ^ s) & 1;
    let imm = s << 24
        | i1 << 23
        | i2 << 22
        | u32::from(first & 0x3ff) << 12
        | u32::from(second & 0x7ff) << 1;
    let offset = ((imm << 7) as i32) >> 7;
    Some((address as i64 + 4 + i64::from(offset)) as u64)
}

#[test]
fn entry_points_are_sg_veneers_filling_the_nsc_section() {
    let image = Image::load();
    let nsc = image.section(".nsc");
    assert_eq!(nsc.size(), 32);
    assert_eq!(nsc.align(), 32);
    assert_eq!(nsc.address() % 32, 0);
    let code = image.section(".interrupts");
    assert_eq!(nsc.address() + nsc.size(), 0x0ffe_2000, "NSC ends S_CODE");

    let mut covered = 0;
    for name in ENTRY_POINTS {
        let (address, size) = image.symbol(name);
        assert_eq!(size, 8, "{name}");
        assert!(
            (nsc.address()..nsc.address() + nsc.size()).contains(&address),
            "{name}"
        );
        let bytes = image.bytes(address, 8);
        assert_eq!(bytes[..4], SG, "{name} starts with SG");
        let [first, second] = halfwords(&bytes[4..])[..] else {
            unreachable!()
        };
        let target = branch_target(address + 4, first, second).expect("B.W after SG");
        let (body, _) = image.symbol(&format!("__acle_se_{name}"));
        assert_eq!(target, body, "{name} branches to its body");
        assert!((code.address()..code.address() + code.size()).contains(&body));
        covered += size;
    }
    assert_eq!(covered, nsc.size(), "only the veneers are in NSC");
}

#[test]
fn every_bxns_follows_the_clearing_sequence() {
    let image = Image::load();
    for name in ENTRY_POINTS {
        let (address, size) = image.symbol(&format!("__acle_se_{name}"));
        let words = halfwords(image.bytes(address, size));
        assert!(words.ends_with(&EXIT), "{name}: {words:04x?}");
    }
    // The handover is the only other non-secure branch, and it clears more.
    let mut count = 0;
    for (name, address, size) in image.secure_functions() {
        for (offset, first, second) in instructions(image.bytes(address, size)) {
            if second.is_none() && first == BXNS_LR {
                count += 1;
                let tail = halfwords(&image.bytes(address, size)[..offset + 2]);
                let cleared = name == "__s_reset"
                    && tail.ends_with(&[0xf380, 0x8c00, 0xf3bf, 0x8f4f, 0xf3bf, 0x8f6f, 0x4774]);
                assert!(cleared || tail.ends_with(&EXIT), "{name} at +{offset:#x}");
            }
        }
    }
    assert_eq!(count, ENTRY_POINTS.len() + 1);
}

/// The fault record's last word is EXC_RETURN. The fixture enables breadcrumbs,
/// so the handler calls a helper that overwrites `lr` before it writes the record.
#[test]
fn fault_handler_saves_exc_return_first() {
    let image = Image::load();
    let (address, _) = image.symbol("__s_fault");
    let first = halfwords(image.bytes(address, 2))[0];
    assert_eq!(first, 0x46f0, "`__s_fault` must start with `mov r8, lr`");
}

/// The words `__s_reset` or `__s_fault` loads from its literal pool, in order.
fn literals(image: &Image<'_>, name: &str) -> Vec<u32> {
    let (address, size) = image.symbol(name);
    instructions(image.bytes(address, size))
        .into_iter()
        .filter_map(|(offset, first, second)| {
            let pc = (address + offset as u64 + 4) & !3;
            let literal = match second {
                None if first & 0xf800 == 0x4800 => pc + u64::from(first & 0xff) * 4,
                Some(second) if first == 0xf8df => pc + u64::from(second & 0xfff),
                _ => return None,
            };
            Some(u32::from_le_bytes(
                image.bytes(literal, 4).try_into().unwrap(),
            ))
        })
        .collect()
}

/// Linux loses its access before the stage writes its state or grants anything.
#[test]
fn reset_closes_the_secure_ram_first() {
    let image = Image::load();
    let loaded = literals(&image, "__s_reset");
    let at = |name: &str| {
        let address = image.symbol(name).0 as u32;
        loaded.iter().position(|word| *word == address)
    };
    let order = ["__s_revoke", "__s_close", "__s_state_start", "__s_grants"].map(at);
    assert!(order.iter().all(Option::is_some), "{order:?}");
    assert!(order.is_sorted(), "{order:?}");
}

/// Linux cannot read the stage's RAM, so the record lies outside it.
#[test]
fn fault_record_is_outside_the_secure_ram() {
    use consortium_pmi_cmse::facts::FAULT_RECORD;
    let image = Image::load();
    for name in ["__s_reset", "__s_fault"] {
        assert!(literals(&image, name).contains(&FAULT_RECORD), "{name}");
    }
    let (top, _) = image.symbol("__s_stack_top");
    assert!(u64::from(FAULT_RECORD) >= top);
}

#[test]
fn secure_functions_use_no_floating_point_or_coprocessor() {
    let image = Image::load();
    let functions = image.secure_functions();
    assert!(functions.iter().any(|(name, ..)| name == "__s_services"));
    for (name, address, size) in functions {
        for (offset, first, second) in instructions(image.bytes(address, size)) {
            // The coprocessor, VFP and MVE encodings are `111x 11xx` in the
            // first halfword of a 32-bit instruction.
            assert!(
                second.is_none() || first & 0xec00 != 0xec00,
                "{name}+{offset:#x}: {first:04x} {:04x}",
                second.unwrap()
            );
        }
    }
}

#[test]
fn service_state_lies_below_the_secure_stack() {
    let image = Image::load();
    let state = image.section(".s_state");
    let (base, _) = image.symbol("__s_stack_base");
    let (top, _) = image.symbol("__s_stack_top");
    let (counts, _) = image.symbol("__s_block_counts");
    let (gates, _) = image.symbol("__s_gate_state");
    assert_eq!(base, state.address() + state.size());
    assert!(top > base);
    for symbol in [counts, gates] {
        assert!((state.address()..base).contains(&symbol));
    }
}
