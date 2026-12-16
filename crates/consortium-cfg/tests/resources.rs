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

//! Ownership reports for the three rich melt-pot manifests.

use std::{fs, path::Path};

use consortium_cfg::{compile_with_diagnostics, emit::resources};

#[test]
fn resource_dumps_match_snapshots() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let examples = root.join("../../examples/melt-pot");
    let dir = root.join("tests/snapshots/resources");
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some_and(|value| value == "1");
    if update {
        fs::create_dir_all(&dir).unwrap();
    }
    for board in ["stm32mp25", "imx93", "imx95"] {
        let manifest = examples.join(board).join("Consortium.rich.toml");
        let source = fs::read_to_string(&manifest).unwrap();
        let frozen = compile_with_diagnostics(&source, &manifest)
            .unwrap_or_else(|error| panic!("{board}: {error}"));
        let actual = resources::render(frozen.ir());
        let path = dir.join(format!("{board}.snap"));
        if update {
            fs::write(path, actual).unwrap();
        } else {
            assert_eq!(fs::read_to_string(path).unwrap(), actual, "{board}");
        }
    }
}
