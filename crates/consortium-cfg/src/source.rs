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

//! Resolves manifest paths to byte spans for diagnostic rendering.

use std::{collections::HashMap, fmt, ops::Range};

use toml_edit::{Document, Item, Table, Value};

/// A path through the TOML tree. Dots inside quoted keys remain part of the key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, serde::Serialize)]
pub struct ManifestPath(Vec<PathPart>);

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(untagged)]
enum PathPart {
    Key(String),
    Index(usize),
}

impl ManifestPath {
    pub(crate) fn starts_with(&self, path: &Self) -> bool {
        !path.0.is_empty() && self.0.starts_with(&path.0)
    }

    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.0.push(PathPart::Key(key.into()));
        self
    }

    pub(crate) fn key_at(&self, index: usize) -> Option<&str> {
        match self.0.get(index)? {
            PathPart::Key(key) => Some(key),
            PathPart::Index(_) => None,
        }
    }

    pub(crate) fn ipc_channel_index(&self) -> Option<usize> {
        if let [
            PathPart::Key(ipc),
            PathPart::Key(channel),
            PathPart::Index(index),
            ..,
        ] = self.0.as_slice()
            && ipc == "ipc"
            && channel == "channel"
        {
            Some(*index)
        } else {
            None
        }
    }

    pub fn index(mut self, index: usize) -> Self {
        self.0.push(PathPart::Index(index));
        self
    }
}

impl fmt::Display for ManifestPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, part) in self.0.iter().enumerate() {
            match part {
                PathPart::Key(key) => {
                    if index != 0 {
                        f.write_str(".")?;
                    }
                    f.write_str(key)?;
                }
                PathPart::Index(index) => write!(f, "[{index}]")?,
            }
        }
        Ok(())
    }
}

/// Where a diagnostic label points. Parse errors already have a byte span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Manifest(ManifestPath),
    Parse(Range<usize>),
    External {
        file: std::path::PathBuf,
        line: usize,
    },
}

/// Spans in the original TOML, including dotted keys, inline tables, and arrays.
#[derive(Debug, Default)]
pub struct SourceMap {
    spans: HashMap<ManifestPath, Range<usize>>,
}

impl SourceMap {
    pub fn new(source: &str) -> Self {
        let mut map = Self::default();
        if let Ok(doc) = Document::parse(source) {
            map.table(ManifestPath::default(), doc.as_table());
        }
        map
    }

    /// Returns the nearest declared span, including for a required field that is absent.
    pub fn span(&self, path: &ManifestPath) -> Option<Range<usize>> {
        let mut path = path.clone();
        while !path.0.is_empty() {
            if let Some(span) = self.spans.get(&path) {
                return Some(span.clone());
            }
            path.0.pop();
        }
        None
    }

    fn insert(&mut self, path: &ManifestPath, span: Option<Range<usize>>) {
        if let Some(span) = span {
            self.spans.insert(path.clone(), span);
        }
    }

    fn table(&mut self, path: ManifestPath, table: &Table) {
        self.insert(&path, table.span());
        for (key, item) in table {
            let path = path.clone().key(key);
            match item {
                Item::Table(table) => self.table(path, table),
                Item::ArrayOfTables(tables) => {
                    self.insert(&path, tables.span());
                    for (index, table) in tables.iter().enumerate() {
                        self.table(path.clone().index(index), table);
                    }
                }
                Item::Value(value) => self.value(path, value),
                Item::None => {}
            }
        }
    }

    fn value(&mut self, path: ManifestPath, value: &Value) {
        self.insert(&path, value.span());
        match value {
            Value::InlineTable(table) => {
                for (key, value) in table {
                    self.value(path.clone().key(key), value);
                }
            }
            Value::Array(array) => {
                for (index, value) in array.iter().enumerate() {
                    self.value(path.clone().index(index), value);
                }
            }
            _ => {}
        }
    }
}
