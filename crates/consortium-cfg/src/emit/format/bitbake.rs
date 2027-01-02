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

#[derive(Debug, Clone, Copy)]
pub enum Operator {
    Assign,
    Immediate,
    Append,
}

impl Operator {
    fn text(self) -> &'static str {
        match self {
            Self::Assign => "=",
            Self::Immediate => ":=",
            Self::Append => "+=",
        }
    }
}

#[derive(Debug)]
pub enum Value {
    Text(String),
    List(Vec<String>),
}

#[derive(Debug, Clone, Copy)]
pub enum Variable {
    Destination,
    UnpackDir,
    BaseLib,
    SystemdUnitDir,
}

impl Variable {
    fn text(self) -> &'static str {
        match self {
            Self::Destination => "${D}",
            Self::UnpackDir => "${UNPACKDIR}",
            Self::BaseLib => "${nonarch_base_libdir}",
            Self::SystemdUnitDir => "${systemd_system_unitdir}",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BbPath {
    prefix: Vec<Variable>,
    literal: String,
}

impl BbPath {
    pub fn new(prefix: &[Variable], literal: impl Into<String>) -> Self {
        Self {
            prefix: prefix.to_vec(),
            literal: literal.into(),
        }
    }

    pub fn package_pattern(&self) -> String {
        let mut pattern: String = self.prefix.iter().map(|part| part.text()).collect();
        // OpenEmbedded splits FILES on whitespace before expanding its globs
        // against the files installed by this recipe.
        for ch in self.literal.chars() {
            match ch {
                ch if ch.is_whitespace() => pattern.push('?'),
                '[' => pattern.push_str("[[]"),
                '*' => pattern.push_str("[*]"),
                '?' => pattern.push_str("[?]"),
                ch => pattern.push(ch),
            }
        }
        pattern
    }

    fn shell(&self) -> String {
        let prefix: String = self.prefix.iter().map(|part| part.text()).collect();
        let literal = self.literal.replace('\'', "'\\''");
        format!("'{prefix}{literal}'")
    }
}

#[derive(Debug)]
pub enum InstallStep {
    Dir {
        dest: BbPath,
    },
    File {
        src: BbPath,
        dest: BbPath,
        mode: u32,
    },
    Tree {
        src: BbPath,
        dest: BbPath,
    },
}

#[derive(Debug, Default)]
pub struct BbFile {
    assignments: Vec<(String, Operator, Value)>,
    pub inherit_systemd: bool,
    pub install: Vec<InstallStep>,
}

impl BbFile {
    pub fn assign(&mut self, var: impl Into<String>, operator: Operator, value: Value) {
        self.assignments.push((var.into(), operator, value));
    }

    pub fn render(&self) -> String {
        let mut out = format!("# {}\n", super::GENERATED);
        for (variable, operator, value) in &self.assignments {
            write!(out, "{variable} {} ", operator.text()).unwrap();
            match value {
                Value::Text(value) => writeln!(out, "\"{}\"", quoted(value)).unwrap(),
                Value::List(items) => {
                    writeln!(out, "\" \\").unwrap();
                    for item in items {
                        writeln!(out, "    {} \\", quoted(item)).unwrap();
                    }
                    writeln!(out, "\"").unwrap();
                }
            }
        }
        if self.inherit_systemd {
            out.push_str("\ninherit systemd\n");
        }
        if !self.install.is_empty() {
            out.push_str("\ndo_install() {\n");
            for step in &self.install {
                match step {
                    InstallStep::Dir { dest } => writeln!(out, "    install -d {}", dest.shell()),
                    InstallStep::File { src, dest, mode } => writeln!(
                        out,
                        "    install -m {mode:04o} {} {}",
                        src.shell(),
                        dest.shell()
                    ),
                    InstallStep::Tree { src, dest } => {
                        writeln!(out, "    cp -R {} {}", src.shell(), dest.shell())
                    }
                }
                .unwrap();
            }
            out.push_str("}\n");
        }
        out
    }
}

fn quoted(value: &str) -> String {
    // BitBake removes the outer quotes without interpreting backslash escapes.
    value
        .replace('"', "${@chr(34)}")
        .replace('\n', "${@chr(10)}")
        .replace('\r', "${@chr(13)}")
}
