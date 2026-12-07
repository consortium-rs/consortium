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

//! Chip-family databases, embedded at compile time and resolved from a chip
//! part number declared in `[profile] chip`.

pub use consortium_cfg_common::database::*;

use crate::error::DataError;
use crate::family::{matches, normalize};

/// A chip-family database bundled into the binary, paired with the part-number
/// prefix that selects it.
struct Embedded {
    /// Lowercase part-number prefix that selects this family (e.g. `stm32mp25`).
    prefix: &'static str,
    /// The raw YAML definition.
    yaml: &'static str,
}

/// All bundled chip-family databases.
///
/// Ordered most-specific prefix first so that, for example, `stm32mp25` is
/// preferred over a hypothetical shorter `stm32mp` prefix.
const DATABASES: &[Embedded] = &[
    Embedded {
        prefix: "stm32mp25",
        yaml: include_str!("../database/memory/stm32mp25.yaml"),
    },
    Embedded {
        prefix: "stm32mp23",
        yaml: include_str!("../database/memory/stm32mp23.yaml"),
    },
    Embedded {
        prefix: "stm32mp21",
        yaml: include_str!("../database/memory/stm32mp21.yaml"),
    },
    Embedded {
        prefix: "mimx952",
        yaml: include_str!("../database/memory/mimx952.yaml"),
    },
    Embedded {
        prefix: "mimx95",
        yaml: include_str!("../database/memory/mimx95.yaml"),
    },
    Embedded {
        prefix: "mimx93",
        yaml: include_str!("../database/memory/mimx93.yaml"),
    },
];

/// Resolves and parses the chip-family database for a chip part number.
///
/// The lookup is a case-insensitive family match: `stm32mp257fak3` resolves to
/// the `stm32mp25` family. A part number of another die that only shares a
/// prefix, such as an i.MX 952 `mimx9529…`, matches nothing (see
/// `crate::family`). Common i.MX aliases (`imx95`, `imx93`) are accepted
/// in addition to the canonical `mimx*` names.
///
/// # Errors
///
/// Returns [`DataError::UnknownChip`] if no family matches, or
/// [`DataError::DatabaseParse`] if the bundled YAML fails to deserialize.
pub fn load(chip: &str) -> Result<ChipDatabase, DataError> {
    let needle = normalize(chip);
    let entry = DATABASES
        .iter()
        .find(|entry| matches(&needle, entry.prefix))
        .ok_or_else(|| DataError::UnknownChip(chip.to_string()))?;

    serde_yaml::from_str(entry.yaml)
        .map_err(|err| DataError::DatabaseParse(chip.to_string(), err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_stm32mp25_from_full_part_number() {
        let database = load("stm32mp257fak3").expect("stm32mp25 family should resolve");
        assert_eq!(database.name, "STM32MP25");
    }

    #[test]
    fn accepts_imx_alias() {
        assert!(load("imx95").is_ok());
    }

    /// Every bundled database parses, and its `name` identifies the family its
    /// own lookup prefix selects.
    ///
    /// This is the invariant that a copy-pasted header breaks: `mimx95.yaml`
    /// once carried `name: MIMX93` (and the i.MX 93 TRM link) while holding
    /// genuine i.MX 95 data, so every consumer that reported the chip family
    /// reported the wrong one.
    #[test]
    fn every_bundled_database_names_its_own_prefix() {
        for entry in DATABASES {
            let database: ChipDatabase = serde_yaml::from_str(entry.yaml)
                .unwrap_or_else(|error| panic!("`{}` should parse: {error}", entry.prefix));
            assert_eq!(
                database.name.to_ascii_lowercase(),
                entry.prefix,
                "`{}` database is named `{}`",
                entry.prefix,
                database.name
            );
        }
    }

    #[test]
    fn bundled_scmi_records_reserve_valid_doorbell_lines_and_buffers() {
        use consortium_pmi_scmi::smt::MIN_LEN;
        use std::collections::HashSet;

        for entry in DATABASES {
            let database = load(entry.prefix).unwrap();
            let expected_count = usize::from(matches!(entry.prefix, "mimx95" | "mimx952"));
            assert_eq!(
                database.platform.scmi.len(),
                expected_count,
                "{}",
                entry.prefix
            );
            for agent in &database.platform.scmi {
                let label = format!("{} SCMI agent {}", entry.prefix, agent.agent);
                let doorbell = database
                    .peripheral
                    .doorbells
                    .iter()
                    .find(|doorbell| doorbell.name == agent.doorbell)
                    .unwrap_or_else(|| panic!("{label}: missing doorbell {}", agent.doorbell));
                let party = doorbell
                    .parties
                    .iter()
                    .find(|party| party.core.core() == agent.core && party.window == agent.window)
                    .unwrap_or_else(|| panic!("{label}: no matching party on {}", doorbell.name));
                let bank_base = u64::from(party.memory);
                let bank_end = bank_base + u64::from(doorbell.window_length.expect("SCMI window"));

                let mut used = HashSet::new();
                let mut a2p = 0;
                for (index, channel) in agent.channels.iter().enumerate() {
                    assert!(
                        u32::from(channel.db) < doorbell.channels && used.insert(channel.db),
                        "{label}: invalid or duplicate line {}",
                        channel.db,
                    );
                    let is_a2p = channel.kind == ScmiChannelKind::A2p;
                    a2p += usize::from(is_a2p);
                    assert_eq!(
                        channel.completion.is_some(),
                        is_a2p,
                        "{label} line {}",
                        channel.db
                    );

                    let window = channel.shmem;
                    let base = u64::from(window.base);
                    let end = base + u64::from(window.length);
                    assert!(
                        base >= bank_base && end <= bank_end,
                        "{label}: buffer outside MU window"
                    );
                    assert!(
                        window.base.is_multiple_of(4)
                            && window.length.is_multiple_of(4)
                            && window.length as usize >= MIN_LEN,
                        "{label}: invalid SMT buffer on line {}",
                        channel.db,
                    );
                    for other in &agent.channels[..index] {
                        let other_base = u64::from(other.shmem.base);
                        let other_end = other_base + u64::from(other.shmem.length);
                        assert!(
                            end <= other_base || other_end <= base,
                            "{label}: buffers for lines {} and {} overlap",
                            channel.db,
                            other.db,
                        );
                    }
                }
                assert_eq!(a2p, 1, "{label}: expected exactly one request channel");
            }
        }
    }

    #[test]
    fn resolves_imx_families_from_full_part_numbers() {
        assert_eq!(load("mimx9596xvt").unwrap().name, "MIMX95");
        assert_eq!(load("mimx9352").unwrap().name, "MIMX93");
        assert_eq!(load("mimx9529avzxn").unwrap().name, "MIMX952");
        assert_eq!(load("imx952").unwrap().name, "MIMX952");
        assert_eq!(load("imx93").unwrap().name, "MIMX93");
    }

    /// i.MX 937 is a separate die whose part numbers merely start with
    /// `mimx93`; resolving it to that family would hand it the wrong memory map.
    #[test]
    fn rejects_other_dies_sharing_an_imx_prefix() {
        for chip in ["mimx9375", "mimx9371xxvtx", "imx937"] {
            assert!(
                matches!(load(chip), Err(DataError::UnknownChip(_))),
                "{chip} should not resolve"
            );
        }
    }

    #[test]
    fn rejects_unknown_chip() {
        assert!(matches!(load("acme9000"), Err(DataError::UnknownChip(_))));
    }
}
