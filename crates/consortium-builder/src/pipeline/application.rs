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

//! Stage 5: compile the Linux application.
//!
//! The AP's generated init module embeds each debug ring's firmware ELF via
//! `include_bytes!`, so this stage substitutes Stage 1's resolved ELF paths into
//! the debug IR before generating that module. Each path is emitted relative to
//! the `CSTI_*` directory the application build is given (see
//! [`embed_locations`](super::elf_map::embed_locations)), so the generated
//! module carries no build-host path.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use consortium_cfg::Frozen;
use consortium_cfg::config::{AcoreName, Party, VisibleCore};

use super::{CargoOptions, PipelineError, elf_map};
use crate::compile::application::ApplicationConfiguration;
use crate::compile::env::{CstiWorkspace, HmiConfig};

pub(super) fn foreign_linux(frozen: &Frozen) -> bool {
    let manifest = frozen.manifest();
    !manifest.endpoints.contains_key(&Party::AcoreNonSecure)
        && manifest.ipc.channels.iter().any(|c| {
            c.endpoints
                .get(&Party::AcoreNonSecure)
                .is_some_and(|p| p.foreign)
        })
}

/// A resolved application build plus its generated AP init module.
pub struct ApplicationBuildPlan {
    /// `cargo build` parameters for the Linux application.
    pub config: ApplicationConfiguration,
    /// Debug images referenced by the generated module, including check stand-ins.
    pub debug_images: Vec<PathBuf>,
    /// Rendered AP init module with the resolved firmware ELF paths.
    pub generated: String,
}

/// Plans the Linux application build.
///
/// `hmi_dist` is `Some` when Stage 3 built the frontend; it only gates whether an
/// [`HmiConfig`] is injected — the *on-target* serve path is derived from
/// `deploy_root`, not the build-host dist. `resolved_dbg_elfs` maps each debug
/// core to the absolute firmware ELF the AP embeds.
pub fn plan_application_build(
    frozen: &Frozen,
    workspace: &CstiWorkspace,
    hmi_dist: Option<&Path>,
    resolved_dbg_elfs: &HashMap<VisibleCore, PathBuf>,
    cargo: CargoOptions,
    ty_crate: &syn::Path,
) -> Result<ApplicationBuildPlan, PipelineError> {
    let root = frozen
        .manifest()
        .endpoints
        .get(&Party::AcoreNonSecure)
        .ok_or_else(|| PipelineError::MissingEndpoint(Party::AcoreNonSecure.to_string()))?;
    let manifest_dir = &workspace.manifest_dir;
    let path = manifest_dir.join(root);

    let target = acore_linux_triple(&frozen.target().database.ap)?;

    // The HMI carrier points the deployed app at its on-target install path
    // under `deploy_root` (Cog: `www/`; PocketJS: `hmi/<app>.{js,pak}`), which a
    // packaging recipe populates from the matching `dist/` subtree.
    let hmi = match (&frozen.manifest().hmi, hmi_dist) {
        (Some(hmi), Some(_)) => Some(HmiConfig::from_hmi(
            hmi,
            &frozen.manifest().profile.deploy_root,
        )),
        _ => None,
    };

    // A relative `[profile] sysroot` is anchored at the manifest directory; an
    // absolute one is used verbatim.
    let sysroot = frozen
        .manifest()
        .profile
        .sysroot
        .as_ref()
        .map(|s| manifest_dir.join(s));

    // Substitute the resolved firmware ELF paths into the debug IR, then generate
    // the AP init module that `include_bytes!`es them.
    let analyses = frozen.analyses()?;
    let embedded = elf_map::embed_locations(resolved_dbg_elfs, workspace);
    consortium_core::log::trace!("rendering AP init module for target {}", target);
    let generated = consortium_cfg::render(consortium_cfg::emit::rust::initialize_application(
        analyses, ty_crate, &embedded,
    ))
    .map_err(|e| {
        consortium_core::log::trace!("AP init codegen render failed: {}", e);
        PipelineError::Codegen(e.to_string())
    })?;

    Ok(ApplicationBuildPlan {
        debug_images: resolved_dbg_elfs.values().cloned().collect(),
        config: ApplicationConfiguration {
            path,
            target,
            release: cargo.release,
            offline: cargo.offline,
            hmi,
            tee_uuid: frozen
                .manifest()
                .tee
                .as_ref()
                .map(|tee| tee.uuid.to_string()),
            sysroot,
            workspace: Some(workspace.clone()),
        },
        generated,
    })
}

/// The Linux Rust target triple for the AP core.
///
/// Derived from the AP core's bitness rather than hardcoded, so a 32-bit A-core
/// (e.g. Cortex-A7) targets armv7 instead of aarch64. This is the Linux/`gnu`
/// ABI, distinct from [`AcoreName::as_rust_triple`]'s bare-metal `-none` triples.
pub(crate) fn acore_linux_triple(ap: &str) -> Result<String, PipelineError> {
    let name: AcoreName = ap
        .parse()
        .map_err(|_| PipelineError::UnknownCore(ap.to_string()))?;
    Ok(if name.is_64_bit() {
        "aarch64-unknown-linux-gnu".to_string()
    } else {
        "armv7-unknown-linux-gnueabihf".to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::resolve_workspace;

    const STM32: &str = include_str!("../../../consortium-cfg/Consortium.example.stm32mp257.toml");

    fn cm33() -> VisibleCore {
        VisibleCore::Mcore("cm33".parse().unwrap())
    }

    #[test]
    fn acore_triple_tracks_bitness() {
        assert_eq!(
            acore_linux_triple("ca35").unwrap(),
            "aarch64-unknown-linux-gnu"
        );
        assert_eq!(
            acore_linux_triple("ca7").unwrap(),
            "armv7-unknown-linux-gnueabihf"
        );
        assert!(acore_linux_triple("bogus").is_err());
    }

    #[test]
    fn plans_application_with_hmi_and_embedded_dbg() {
        let frozen = crate::pipeline::compile_manifest(STM32).expect("manifest loads");
        let ty_crate: syn::Path = syn::parse_str("::shared").unwrap();
        let resolved = HashMap::from([(cm33(), PathBuf::from("/build/cm33.elf"))]);

        let plan = plan_application_build(
            &frozen,
            &resolve_workspace(&frozen, Path::new("/proj")).unwrap(),
            Some(Path::new("/build/website/dist")),
            &resolved,
            CargoOptions {
                release: true,
                offline: true,
            },
            &ty_crate,
        )
        .expect("plan succeeds");

        assert_eq!(plan.config.path, Path::new("/proj/app"));
        assert_eq!(plan.config.target, "aarch64-unknown-linux-gnu");
        assert!(plan.config.release);
        // The shared cargo flags reach the application plan too.
        assert!(plan.config.offline);

        // The HMI serve path resolves under the deploy root, not the build dist.
        let hmi = plan.config.hmi.expect("hmi injected");
        assert_eq!(
            hmi,
            HmiConfig::Cog {
                dist: "/opt/consortium/www".to_string(),
                debug_url: Some("http://127.0.0.1:5173/".to_string()),
            }
        );

        // The generated AP module embeds the resolved firmware ELF.
        assert!(
            plan.generated
                .contains("include_bytes!(\"/build/cm33.elf\")")
        );
        // The AP is the debug host: it reads rings, it never initializes a logger.
        assert!(!plan.generated.contains("ConsortiumLogger"));

        // The stm32 example does not declare a sysroot, so none is planned.
        assert!(plan.config.sysroot.is_none());
    }

    #[test]
    fn embeds_debug_elf_relative_to_mcu_path() {
        // The usual shape: the ELF sits under the nested firmware crate's
        // `target/`, so the module names it through `CSTI_MCU_PATH` and the build
        // is given that variable.
        let frozen = crate::pipeline::compile_manifest(STM32).expect("manifest loads");
        let ty_crate: syn::Path = syn::parse_str("::shared").unwrap();
        let workspace = resolve_workspace(&frozen, Path::new("/proj")).unwrap();
        let elf = "/proj/firmware/target/thumbv8m.main-none-eabihf/debug/mcu_original.elf";

        let plan = plan_application_build(
            &frozen,
            &workspace,
            None,
            &HashMap::from([(cm33(), PathBuf::from(elf))]),
            CargoOptions::default(),
            &ty_crate,
        )
        .expect("plan succeeds");

        assert!(!plan.generated.contains("/proj"), "{}", plan.generated);
        assert!(
            plan.generated.contains("::core::env!(\"CSTI_MCU_PATH\")"),
            "{}",
            plan.generated
        );
        assert!(
            plan.generated
                .contains("\"/target/thumbv8m.main-none-eabihf/debug/mcu_original.elf\"")
        );
        assert_eq!(plan.config.workspace, Some(workspace));
    }

    #[test]
    fn relative_profile_sysroot_anchors_at_manifest_dir() {
        let toml = STM32.replace(
            "deploy_root = \"/opt/consortium\"",
            "deploy_root = \"/opt/consortium\"\nsysroot     = \"sdk/sysroot\"",
        );
        let frozen = crate::pipeline::compile_manifest(&toml).expect("manifest loads");
        let ty_crate: syn::Path = syn::parse_str("::shared").unwrap();

        let plan = plan_application_build(
            &frozen,
            &resolve_workspace(&frozen, Path::new("/proj")).unwrap(),
            None,
            &HashMap::from([(cm33(), PathBuf::from("/build/cm33.elf"))]),
            CargoOptions::default(),
            &ty_crate,
        )
        .expect("plan succeeds");

        assert_eq!(
            plan.config.sysroot.as_deref(),
            Some(Path::new("/proj/sdk/sysroot"))
        );
    }

    #[test]
    fn absolute_profile_sysroot_used_verbatim() {
        let toml = STM32.replace(
            "deploy_root = \"/opt/consortium\"",
            "deploy_root = \"/opt/consortium\"\nsysroot     = \"/sdk/target/sysroot\"",
        );
        let frozen = crate::pipeline::compile_manifest(&toml).expect("manifest loads");
        let ty_crate: syn::Path = syn::parse_str("::shared").unwrap();

        let plan = plan_application_build(
            &frozen,
            &resolve_workspace(&frozen, Path::new("/proj")).unwrap(),
            None,
            &HashMap::from([(cm33(), PathBuf::from("/build/cm33.elf"))]),
            CargoOptions::default(),
            &ty_crate,
        )
        .expect("plan succeeds");

        assert_eq!(
            plan.config.sysroot.as_deref(),
            Some(Path::new("/sdk/target/sysroot"))
        );
    }

    #[test]
    fn omits_hmi_when_frontend_not_built() {
        let frozen = crate::pipeline::compile_manifest(STM32).expect("manifest loads");
        let ty_crate: syn::Path = syn::parse_str("::shared").unwrap();
        let plan = plan_application_build(
            &frozen,
            &resolve_workspace(&frozen, Path::new("/proj")).unwrap(),
            None,
            &HashMap::from([(cm33(), PathBuf::from("/build/cm33.elf"))]),
            CargoOptions::default(),
            &ty_crate,
        )
        .expect("plan succeeds");
        assert!(plan.config.hmi.is_none());
    }
}
