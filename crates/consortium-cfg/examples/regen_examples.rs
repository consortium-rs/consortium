// Dev tool: regenerate the checked-in `consortium.gen.rs` for the melt-pot
// example app/mcu crates from their `Consortium.toml`, mirroring what
// `consortium-builder` does (`consortium_cfg::render(rust::initialize(ir, core, ty))`).
//
// Run with: cargo run -p consortium-cfg --example regen_examples

use std::path::Path;

use consortium_cfg::{compile_with_diagnostics, emit::rust};
use consortium_cfg_common::config::{Party, VisibleCore};

fn main() {
    for (manifest_dir, shared_ident) in [
        ("examples/melt-pot/stm32mp25", "melt_pot_shared"),
        ("examples/melt-pot/imx95", "melt_pot_shared"),
        ("examples/melt-pot/imx93", "melt_pot_shared"),
    ] {
        let dir = Path::new(manifest_dir);
        let manifest = dir.join("Consortium.toml");
        let toml = std::fs::read_to_string(&manifest).expect("read manifest");
        let frozen = compile_with_diagnostics(&toml, &manifest).expect("parse/validate manifest");
        let ir = frozen.analyses().expect("analyze manifest");
        let ty_crate: syn::Path = syn::parse_str(&format!("::{shared_ident}")).unwrap();

        for (party, root) in &frozen.manifest().endpoints {
            // Only the app (non-secure A-core) and controller crates `include!`
            // the generated module; the secure/TA crate does not.
            let core = party.core();
            let is_app = matches!(party, Party::AcoreNonSecure);
            let is_mcu = matches!(core, VisibleCore::Mcore(_));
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
