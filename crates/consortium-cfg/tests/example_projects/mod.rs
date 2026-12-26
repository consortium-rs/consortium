// SPDX-License-Identifier: Apache-2.0

use std::path::{Path, PathBuf};

/// Only descend into project directories, never Cargo output or staged firmware.
pub fn manifests() -> Vec<(&'static str, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut cases = Vec::new();
    for family in ["imx93", "imx95", "stm32mp25"] {
        let family_dir = root.join(family);
        for parent in [&family_dir, &family_dir.join("hil")] {
            for entry in parent.read_dir().unwrap() {
                let path = entry.unwrap().path().join("Consortium.toml");
                if path.is_file() {
                    cases.push((family, path));
                }
            }
        }
    }
    cases.sort();
    cases
}
