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

/// `[profile]` section.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// Full chip part number, e.g. `stm32mp257fak3`. Resolved against the chip
    /// database to pick the matching family definition.
    pub chip: String,
    /// Optional development-board device-tree file stem, matched in the Linux
    /// checkout passed to `csti build --linux` (e.g. `stm32mp257f-dk`,
    /// `imx95-15x15-frdm`). When set, the Linux device tree is built on top of
    /// that board `.dts`; when unset, the generic SoC `.dtsi` is selected.
    ///
    /// This is the *full file stem* (no `.dts` extension), not a short board
    /// token, so the match is unambiguous.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devkit: Option<String>,
    /// Shared crate location
    pub shared: String,
    /// On-target root under which the build pipeline's artifacts are expected to
    /// be installed by a downstream packaging recipe (e.g. `/opt/consortium`).
    ///
    /// This is a *naming convention only*: the pipeline never writes to a live
    /// target filesystem. It is used to compose the HMI dist path, the systemd
    /// unit's `ExecStart=`/`WorkingDirectory=`, and the firmware install
    /// location a bitbake recipe consumes.
    pub deploy_root: String,
    /// Optional Yocto/OpenSTLinux target sysroot used when cross-compiling the
    /// Linux application. When set, it takes priority over the `SDKTARGETSYSROOT`
    /// / `OECORE_TARGET_SYSROOT` environment variables, so a build does not need
    /// an SDK environment-setup script to be sourced. A relative path is resolved
    /// against the manifest directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sysroot: Option<String>,
    /// Optional kernel recipe name (`PN`) the build targets, e.g.
    /// `linux-stm32mp` or `linux-imx`. When set and the manifest declares UIO
    /// devices, the pipeline emits a `<kernel_recipe>_%.bbappend` under
    /// `dist/kernel/` that merges the generated UIO config fragment into the
    /// kernel build. Without it, the fragment is still staged but no bbappend is
    /// generated (the integrator wires it into their kernel recipe manually).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernel_recipe: Option<String>,
    /// Timer instance for the controller time driver. Omit to use the family
    /// default (STM32MP2 TIM2 or i.MX9 LPIT1).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "timer_name"
    )]
    pub time_driver: Option<String>,
    /// How the endpoint crates are arranged into Cargo workspaces, which decides
    /// where their `target/` directories live. Defaults to
    /// [`Workspace::Nested`].
    #[serde(default)]
    pub workspace: Workspace,
}

/// Directory containing the generated Rust module for an endpoint.
pub const CSTI_OUT_DIR_ENV: &str = "CSTI_OUT_DIR";
/// Standalone Cargo adapter override for the system manifest file.
pub const CSTI_MANIFEST_ENV: &str = "CSTI_MANIFEST";
/// Standalone Cargo adapter override for the CLI executable.
pub const CSTI_ENV: &str = "CSTI";

/// Environment variable the builder sets on every endpoint `cargo` invocation to
/// the absolute directory containing `Consortium.toml`.
pub const CSTI_MANIFEST_PATH_ENV: &str = "CSTI_MANIFEST_PATH";

/// Environment variable the builder sets on every endpoint `cargo` invocation to
/// the absolute root of the controller-core firmware crate, when the manifest
/// declares exactly one.
pub const CSTI_MCU_PATH_ENV: &str = "CSTI_MCU_PATH";

/// Environment variable the builder sets on the `cargo` invocation of a firmware
/// whose time driver is SysTick. `#[consortium_runtime_mcu::main]` reads it with
/// `option_env!` and keeps the core from sleeping, because SysTick does not keep time
/// across sleep on every part (i.MX 93, 2026-12-21). `consortium-macros-impl` holds
/// the same literal.
pub const NEVER_SLEEP_ENV: &str = "CONSORTIUM_NEVER_SLEEP";

/// Select the RPMsg resource table for this firmware build only.
pub const RPMSG_ENV: &str = "CONSORTIUM_RPMSG";

/// `[profile] workspace`: the Cargo workspace layout of the endpoint crates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Workspace {
    /// Every endpoint crate is a member of one Cargo workspace rooted beside
    /// `Consortium.toml`, so all of them share `<manifest dir>/target/`. The
    /// manifest directory must therefore hold the workspace root `Cargo.toml`.
    Unified,
    /// Each endpoint crate is its own Cargo project with its own `target/`
    /// beside its `Cargo.toml` (the melt-pot examples' layout).
    #[default]
    Nested,
}

impl Workspace {
    /// The `CSTI_*` variable naming the directory whose `target/` holds the
    /// controller-core firmware's build output: the manifest directory for
    /// [`Unified`](Self::Unified), the firmware crate for [`Nested`](Self::Nested).
    pub fn firmware_target_base_env(self) -> &'static str {
        match self {
            Self::Unified => CSTI_MANIFEST_PATH_ENV,
            Self::Nested => CSTI_MCU_PATH_ENV,
        }
    }
}

fn timer_name<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    struct TimerName;

    impl serde::de::Visitor<'_> for TimerName {
        type Value = String;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a timer instance name")
        }

        fn visit_str<E: serde::de::Error>(self, name: &str) -> Result<String, E> {
            Ok(name.into())
        }

        fn visit_bool<E: serde::de::Error>(self, enabled: bool) -> Result<String, E> {
            Err(E::custom(if enabled {
                "time_driver = true is redundant. Omit the key to use the family default"
            } else {
                "every controller core gets a time driver. Use `systick` (SUP-D5) for a time driver that needs no peripheral"
            }))
        }
    }

    deserializer.deserialize_any(TimerName).map(Some)
}
