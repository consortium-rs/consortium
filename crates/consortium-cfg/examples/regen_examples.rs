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

// Dev tool: regenerate the checked-in `consortium.gen.rs` for the melt-pot
// example app/mcu crates from their `Consortium.toml`, mirroring what
// `consortium-builder` does (`consortium_cfg::render(rust::initialize(ir, core, ty))`).
//
// Run with: cargo run -p consortium-cfg --example regen_examples

use std::path::Path;

use consortium_cfg::{compile_with_diagnostics, emit::rust};
use consortium_data::config::{Party, VisibleCore};

fn main() {
    for (manifest_dir, manifest_name) in [
        ("examples/melt-pot/stm32mp25", "Consortium.toml"),
        ("examples/melt-pot/imx95", "Consortium.toml"),
        ("examples/melt-pot/imx95", "Consortium.scmi.toml"),
        ("examples/melt-pot/imx93", "Consortium.toml"),
    ] {
        let dir = Path::new(manifest_dir);
        let manifest = dir.join(manifest_name);
        let toml = std::fs::read_to_string(&manifest).expect("read manifest");
        let frozen = compile_with_diagnostics(&toml, &manifest).expect("parse/validate manifest");
        let ir = frozen.analyses().expect("analyze manifest");
        let ty_crate: syn::Path = syn::parse_str("::melt_pot_shared").unwrap();

        for (party, root) in &frozen.manifest().endpoints {
            // Only the app (non-secure A-core) and controller crates `include!`
            // the generated module; the secure/TA crate does not.
            let core = party.core();
            let is_app = matches!(party, Party::AcoreNonSecure);
            let is_mcu = matches!(core, VisibleCore::Mcore(_));
            // The SCMI variant shares the default app and has its own firmware.
            if is_app && manifest_name == "Consortium.scmi.toml" {
                continue;
            }
            if !(is_app || is_mcu) {
                continue;
            }
            let out = dir.join(root).join("src").join("consortium.gen.rs");
            if !out.parent().map(Path::exists).unwrap_or(false) {
                continue;
            }
            let rendered = consortium_cfg::render(rust::initialize(ir, core, &ty_crate))
                .expect("render codegen");
            std::fs::write(&out, rendered).expect("write gen.rs");
            println!("wrote {}", out.display());
        }
    }
}
