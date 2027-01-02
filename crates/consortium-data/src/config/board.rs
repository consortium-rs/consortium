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

//! Linux board inputs.

use std::path::PathBuf;

/// A kernel development board or a project-owned device tree.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(
    untagged,
    deny_unknown_fields,
    expecting = "exactly one of board.devkit or board.dts, with include_dirs only for board.dts"
)]
pub enum Board {
    Devkit {
        devkit: String,
    },
    Custom {
        dts: PathBuf,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        include_dirs: Vec<PathBuf>,
    },
}

/// Boot configuration paired with a vendor Linux board source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootDefaults {
    OpTee(&'static str),
    SystemManager(&'static str),
    SecureStage,
    LinuxOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub family: &'static str,
    pub source: &'static str,
    /// Preferred label in the vendor tree. Compatible matching supports BSP revisions.
    pub remoteproc: Option<&'static str>,
    pub boot: BootDefaults,
}

pub fn preset(name: &str) -> Option<Preset> {
    use BootDefaults::{LinuxOnly, OpTee, SecureStage, SystemManager};
    let (family, source, remoteproc, boot) = match name {
        "stm32mp215f-dk" => (
            "STM32MP21",
            "stm32mp215f-dk.dts",
            Some("m33_rproc"),
            OpTee("stm32mp215f-dk-ca35tdcid"),
        ),
        "stm32mp235f-dk" => (
            "STM32MP23",
            "stm32mp235f-dk.dts",
            Some("m33_rproc"),
            OpTee("stm32mp235f-dk-ca35tdcid"),
        ),
        "stm32mp257f-dk" => (
            "STM32MP25",
            "stm32mp257f-dk.dts",
            Some("m33_rproc"),
            OpTee("stm32mp257f-dk-ca35tdcid"),
        ),
        "imx91-11x11-frdm" => ("MIMX91", "imx91-11x11-frdm.dts", None, LinuxOnly),
        "imx93-11x11-frdm" => ("MIMX93", "imx93-11x11-frdm.dts", Some("cm33"), SecureStage),
        "imx95-15x15-frdm" => (
            "MIMX95",
            "imx95-15x15-frdm.dts",
            Some("cm7"),
            SystemManager("configs/other/mx95frdmrpmsg.cfg"),
        ),
        "imx95-15x15-frdm-rpmsg" => (
            "MIMX95",
            "imx95-15x15-frdm-rpmsg.dts",
            Some("cm7"),
            SystemManager("configs/other/mx95frdmrpmsg.cfg"),
        ),
        "imx95-19x19-evk" => (
            "MIMX95",
            "imx95-19x19-evk.dts",
            Some("cm7"),
            SystemManager("configs/other/mx95evkrpmsg.cfg"),
        ),
        "imx952-evk" => (
            "MIMX952",
            "imx952-evk.dts",
            Some("cm7"),
            SystemManager("configs/other/mx952evkrpmsg.cfg"),
        ),
        _ => return None,
    };
    Some(Preset {
        family,
        source,
        remoteproc,
        boot,
    })
}

impl Board {
    pub fn preset(&self) -> Option<Preset> {
        match self {
            Self::Devkit { devkit } => preset(devkit),
            Self::Custom { .. } => None,
        }
    }
}
