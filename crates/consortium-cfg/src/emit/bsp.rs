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

//! Kernel and root filesystem integration artifacts.

use std::fmt::Write as _;

use crate::{
    CfgError, Frozen,
    ir::{Origin, ResourceInfo},
    target::Family,
};

use super::format::{
    bitbake::{BbFile, BbPath, InstallStep, Operator, Value as BbValue, Variable},
    kconfig::{KconfigFragment, Value},
};

pub const KCONFIG_NAME: &str = "consortium.cfg";
pub const UIO_MODULE: &str = "uio_pdrv_genirq";

pub fn kernel_fragment(frozen: &Frozen) -> Result<KconfigFragment, CfgError> {
    let mut fragment = KconfigFragment::default();
    let layout = &frozen.analyses()?.linux;
    let origins = |select: fn(&ResourceInfo) -> bool| -> Vec<Origin> {
        frozen
            .ir()
            .resources()
            .iter()
            .filter(|resource| select(&resource.info))
            .flat_map(|resource| resource.grants.iter().map(|grant| grant.origin.clone()))
            .collect()
    };
    if !layout.uio.devices.is_empty() {
        let origins = origins(|info| {
            matches!(
                info,
                ResourceInfo::SharedMemory(_) | ResourceInfo::Doorbell { .. }
            )
        });
        fragment.set("UIO", Value::BuiltIn, &origins)?;
        fragment.set("UIO_PDRV_GENIRQ", Value::Module, &origins)?;
    }
    if !layout.memory.remoteproc.is_empty() || !layout.rpmsg.is_empty() {
        let origins = origins(|info| matches!(info, ResourceInfo::RemoteprocMemory { .. }));
        fragment.set("REMOTEPROC", Value::BuiltIn, &origins)?;
        fragment.set(
            match frozen.target().family {
                Family::Stm32mp2 => "STM32_RPROC",
                Family::Imx93 | Family::Imx95 => "IMX_REMOTEPROC",
            },
            Value::BuiltIn,
            &origins,
        )?;
    }
    if !layout.rpmsg.is_empty() {
        let origins = origins(|info| matches!(info, ResourceInfo::Doorbell { .. }));
        let driver = match frozen.target().family {
            Family::Stm32mp2 => "STM32_IPCC",
            _ => "IMX_MBOX",
        };
        for symbol in ["MAILBOX", driver, "RPMSG", "RPMSG_VIRTIO", "RPMSG_CHAR"] {
            fragment.set(symbol, Value::BuiltIn, &origins)?;
        }
    }
    Ok(fragment)
}

pub fn kernel_files(frozen: &Frozen) -> Result<Vec<(String, String)>, CfgError> {
    let fragment = kernel_fragment(frozen)?;
    if fragment.is_empty() {
        return Ok(Vec::new());
    }
    let mut files = vec![(KCONFIG_NAME.into(), fragment.render())];
    if let Some(recipe) = &frozen.manifest().profile.kernel_recipe {
        if !recipe
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_+.".contains(&byte))
            || recipe.is_empty()
        {
            return Err(CfgError::Manifest(format!(
                "invalid kernel recipe name {recipe:?}"
            )));
        }
        let append = kernel_append(
            recipe,
            fragment.get("UIO_PDRV_GENIRQ") == Some(Value::Module),
        );
        files.push((format!("{recipe}_%.bbappend"), append.render()));
    }
    Ok(files)
}

fn kernel_append(recipe: &str, uio: bool) -> BbFile {
    let mut file = BbFile::default();
    file.assign(
        "FILESEXTRAPATHS:prepend",
        Operator::Immediate,
        BbValue::Text("${THISDIR}:".into()),
    );
    file.assign(
        "SRC_URI",
        Operator::Append,
        BbValue::List(vec![format!("file://{KCONFIG_NAME}")]),
    );
    // OpenSTLinux merges an explicit fragment list. kernel-yocto discovers
    // the .cfg from SRC_URI, then adds it to the kernel metadata.
    if recipe == "linux-stm32mp" {
        file.assign(
            "KERNEL_CONFIG_FRAGMENTS:append",
            Operator::Assign,
            BbValue::List(vec![format!("${{UNPACKDIR}}/{KCONFIG_NAME}")]),
        );
    }
    if uio {
        for variable in ["KERNEL_MODULE_AUTOLOAD", "KERNEL_MODULE_PROBECONF"] {
            file.assign(variable, Operator::Append, BbValue::Text(UIO_MODULE.into()));
        }
        file.assign(
            format!("module_conf_{UIO_MODULE}"),
            Operator::Assign,
            BbValue::Text(format!("options {UIO_MODULE} of_id=generic-uio")),
        );
    }
    file
}

#[derive(Debug, Clone, Copy)]
pub enum HmiAssets {
    Web,
    Pocket,
}

#[derive(Debug, Clone)]
pub struct RecipeSpec {
    pub recipe_name: String,
    pub deploy_root: String,
    pub app_bin: Option<String>,
    pub firmware: Vec<String>,
    pub ta: Option<String>,
    pub hmi: Option<HmiAssets>,
    pub systemd_unit: Option<String>,
    pub uio: bool,
}

impl RecipeSpec {
    pub fn file(&self) -> BbFile {
        use Variable::{BaseLib, Destination, SystemdUnitDir, UnpackDir};
        let deploy = self.deploy_root.trim_end_matches('/');
        let mut file = BbFile::default();
        let mut sources = Vec::new();
        let mut package = Vec::new();
        let mut install_files =
            |stage: &str, prefix: &[Variable], directory: String, names: &[String], mode: u32| {
                if names.is_empty() {
                    return;
                }
                let mut dest_vars = vec![Destination];
                dest_vars.extend_from_slice(prefix);
                file.install.push(InstallStep::Dir {
                    dest: BbPath::new(&dest_vars, &directory),
                });
                for name in names {
                    sources.push(format!("file://{stage}/{name}"));
                    file.install.push(InstallStep::File {
                        src: BbPath::new(&[UnpackDir], format!("/{stage}/{name}")),
                        dest: BbPath::new(&dest_vars, format!("{directory}/{name}")),
                        mode,
                    });
                    package
                        .push(BbPath::new(prefix, format!("{directory}/{name}")).package_pattern());
                }
            };
        install_files(
            "app",
            &[],
            format!("{deploy}/app"),
            self.app_bin.as_slice(),
            0o755,
        );
        let mut firmware = self.firmware.clone();
        firmware.sort_unstable();
        install_files("firmware", &[BaseLib], "/firmware".into(), &firmware, 0o644);
        install_files(
            "systemd",
            &[SystemdUnitDir],
            String::new(),
            self.systemd_unit.as_slice(),
            0o644,
        );
        if let Some(ta) = &self.ta {
            install_files(
                "ta",
                &[BaseLib],
                "/optee_armtz".into(),
                std::slice::from_ref(ta),
                0o444,
            );
        }
        if let Some(hmi) = self.hmi {
            let dir = match hmi {
                HmiAssets::Web => "www",
                HmiAssets::Pocket => "hmi",
            };
            sources.push(format!("file://{dir}"));
            file.install.push(InstallStep::Dir {
                dest: BbPath::new(&[Destination], format!("{deploy}/{dir}")),
            });
            file.install.push(InstallStep::Tree {
                src: BbPath::new(&[UnpackDir], format!("/{dir}/.")),
                dest: BbPath::new(&[Destination], format!("{deploy}/{dir}/")),
            });
            package.push(BbPath::new(&[], format!("{deploy}/{dir}")).package_pattern());
        }
        file.assign(
            "SUMMARY",
            Operator::Assign,
            BbValue::Text("Consortium application bundle".into()),
        );
        file.assign("LICENSE", Operator::Assign, BbValue::Text("CLOSED".into()));
        file.assign(
            "FILESEXTRAPATHS:prepend",
            Operator::Immediate,
            BbValue::Text("${THISDIR}:".into()),
        );
        file.assign("SRC_URI", Operator::Assign, BbValue::List(sources));
        file.assign("S", Operator::Assign, BbValue::Text("${UNPACKDIR}".into()));
        if let Some(unit) = &self.systemd_unit {
            file.assign(
                "SYSTEMD_SERVICE:${PN}",
                Operator::Assign,
                BbValue::Text(unit.clone()),
            );
            file.inherit_systemd = true;
        }
        if self.uio {
            file.assign(
                "RDEPENDS:${PN}",
                Operator::Append,
                BbValue::Text("kernel-module-uio-pdrv-genirq".into()),
            );
        }
        file.assign("FILES:${PN}", Operator::Append, BbValue::List(package));
        file
    }
}

/// The integration guide written alongside the staged hardware and application artifacts.
pub fn dist_readme(
    board_source: Option<&str>,
    kernel: &[String],
    platform: bool,
    uio: bool,
    recipe: Option<&str>,
) -> String {
    let mut out = String::from("# Consortium distribution\n\n");
    out.push_str("Generated endpoints are staged under `app/` or `firmware/`. A generated Linux application includes a service under `systemd/`. Optional trusted application and HMI files are under `ta/`, `www/`, or `hmi/`.\n");
    if let Some(name) = board_source {
        out.push_str("\n## Linux device tree\n\n");
        let dtb = name.strip_suffix(".dts").unwrap_or(name);
        writeln!(out, "- Add `dts/linux/consortium.dtsi` as the last include of your BSP board source, or compile `dts/linux/{name}` directly. The complete source already contains the Consortium edits.\n- Trace grants, reservations and disabled nodes in `dts/linux/consortium-origins.json`.\n- The compiled tree is staged as `dts/linux/{dtb}.dtb`.").unwrap();
    }
    if !kernel.is_empty() {
        out.push_str("\n## Kernel configuration\n\n");
        for name in kernel {
            writeln!(out, "- `kernel/{name}`").unwrap();
        }
        out.push_str("\nCopy these files together into the BSP's kernel recipe directory. If a .bbappend was not generated, merge the fragment and module settings in the kernel recipe.\n");
    }
    if uio {
        out.push_str("\nThe kernel configuration enables `uio_pdrv_genirq` as a module. Install `kernel-module-uio-pdrv-genirq` with the application. The kernel recipe should autoload the module with `of_id=generic-uio`. For a kernel built without module support, build the driver into the kernel and add `uio_pdrv_genirq.of_id=generic-uio` to the kernel command line.\n");
    }
    if platform {
        out.push_str("\n## Boot firmware\n\nThe firmware only reaches its peripherals, pins and shared memory if the board's boot firmware gives them to its core. `platform/README.md` lists the entries to merge and where each one goes.\n");
    }
    if let Some(recipe) = recipe {
        writeln!(out, "\n## Yocto application recipe\n\nCopy `{recipe}.bb` and its sibling artifact directories into the application layer. Use the kernel recipe for the device tree and kernel fragment.").unwrap();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stm32_explicitly_lists_the_fragment_and_both_load_uio() {
        for recipe in ["linux-imx", "linux-stm32mp"] {
            let append = kernel_append(recipe, true).render();
            assert!(append.contains("file://consortium.cfg"));
            assert_eq!(
                append.contains("KERNEL_CONFIG_FRAGMENTS:append"),
                recipe == "linux-stm32mp"
            );
            if recipe == "linux-stm32mp" {
                assert!(append.contains("${UNPACKDIR}/consortium.cfg"));
            }
            assert!(append.contains("KERNEL_MODULE_AUTOLOAD += \"uio_pdrv_genirq\""));
            assert!(append.contains("KERNEL_MODULE_PROBECONF += \"uio_pdrv_genirq\""));
            assert!(append.contains(
                "module_conf_uio_pdrv_genirq = \"options uio_pdrv_genirq of_id=generic-uio\""
            ));
        }
        assert!(
            !kernel_append("linux-stm32mp", false)
                .render()
                .contains("uio_pdrv_genirq")
        );
    }

    #[test]
    fn pocket_recipe_installs_from_unpackdir_and_depends_on_uio() {
        let recipe = RecipeSpec {
            recipe_name: "example".into(),
            deploy_root: r#"/opt/consortium "apps""#.into(),
            app_bin: Some("melt-pot-app".into()),
            firmware: vec!["cm33.elf".into()],
            ta: None,
            hmi: Some(HmiAssets::Pocket),
            systemd_unit: Some("consortium-app.service".into()),
            uio: true,
        }
        .file()
        .render();

        assert!(recipe.contains("file://hmi"));
        assert!(recipe.contains(r#"cp -R '${UNPACKDIR}/hmi/.' '${D}/opt/consortium "apps"/hmi/'"#));
        assert!(recipe.contains("/opt/consortium?${@chr(34)}apps${@chr(34)}/hmi"));
        assert!(recipe.contains("RDEPENDS:${PN} += \"kernel-module-uio-pdrv-genirq\""));
        assert!(!recipe.contains("file://www"));
        assert!(!recipe.contains("file://kernel"));
        assert!(!recipe.contains("${WORKDIR}"));
    }
}
