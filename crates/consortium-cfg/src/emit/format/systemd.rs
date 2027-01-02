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

use std::fmt::Write as _;

/// How systemd should restart the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SystemdRestartPolicy {
    /// Never restart automatically.
    No,
    /// Restart only on non-clean exit (the default).
    #[default]
    OnFailure,
    /// Always restart.
    Always,
}

impl SystemdRestartPolicy {
    /// The `Restart=` value for this policy.
    fn as_str(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::OnFailure => "on-failure",
            Self::Always => "always",
        }
    }
}

/// Parameters for the application's systemd service unit.
#[derive(Debug, Clone)]
pub struct SystemdUnitConfig {
    /// Unit name without the `.service` suffix (e.g. `consortium-app`).
    pub unit_name: String,
    /// `ExecStart=` command (typically `{deploy_root}/app/<binary>`).
    pub exec_start: String,
    /// `WorkingDirectory=` (typically `{deploy_root}/app`).
    pub working_directory: String,
    /// Human-readable `Description=`; a default is used when absent.
    pub description: Option<String>,
    /// Restart policy.
    pub restart: SystemdRestartPolicy,
}

impl Default for SystemdUnitConfig {
    fn default() -> Self {
        Self {
            unit_name: "consortium-app".to_string(),
            exec_start: String::new(),
            working_directory: String::new(),
            description: None,
            restart: SystemdRestartPolicy::default(),
        }
    }
}

impl SystemdUnitConfig {
    /// The file name this unit is written as (`<unit_name>.service`).
    pub fn file_name(&self) -> String {
        format!("{}.service", self.unit_name)
    }
}

/// Renders a systemd service with a literal executable path.
pub fn render_unit(config: &SystemdUnitConfig) -> String {
    let description = config
        .description
        .as_deref()
        .unwrap_or("Consortium application daemon");
    let mut out = format!("# {}\n", super::GENERATED);
    section(
        &mut out,
        "Unit",
        &[("Description", description), ("After", "network.target")],
    );
    let exec = path_word(&config.exec_start.replace('$', "$$"));
    // systemd reads WorkingDirectory as a single literal path.
    let working = config.working_directory.replace('%', "%%");
    section(
        &mut out,
        "Service",
        &[
            ("Type", "simple"),
            ("ExecStart", &exec),
            ("WorkingDirectory", &working),
            ("Restart", config.restart.as_str()),
        ],
    );
    section(&mut out, "Install", &[("WantedBy", "multi-user.target")]);
    out
}

fn section(out: &mut String, name: &str, values: &[(&str, &str)]) {
    writeln!(out, "\n[{name}]").unwrap();
    for (key, value) in values {
        let value = value.replace('\n', "\\n").replace('\r', "\\r");
        writeln!(out, "{key}={value}").unwrap();
    }
}

fn path_word(value: &str) -> String {
    let value = value.replace('%', "%%");
    if value
        .chars()
        .any(|ch| ch.is_whitespace() || matches!(ch, '"' | '\'' | '\\'))
    {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        value
    }
}
