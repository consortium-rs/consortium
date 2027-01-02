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

use std::{collections::BTreeMap, fmt::Write as _};

use crate::{CfgError, ir::Origin};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    BuiltIn,
    Module,
    Disabled,
    Number(i64),
}

#[derive(Debug, Default)]
pub struct KconfigFragment {
    symbols: BTreeMap<&'static str, (Value, Vec<Origin>)>,
}

impl KconfigFragment {
    pub fn set(
        &mut self,
        symbol: &'static str,
        value: Value,
        origins: &[Origin],
    ) -> Result<(), CfgError> {
        let (current, recorded) = self
            .symbols
            .entry(symbol)
            .or_insert_with(|| (value, Vec::new()));
        if *current != value {
            return Err(CfgError::Manifest(format!(
                "conflicting settings for CONFIG_{symbol}"
            )));
        }
        for origin in origins {
            if !recorded.contains(origin) {
                recorded.push(origin.clone());
            }
        }
        Ok(())
    }

    pub fn get(&self, symbol: &str) -> Option<Value> {
        self.symbols.get(symbol).map(|(value, _)| *value)
    }

    pub fn is_empty(&self) -> bool {
        self.symbols.is_empty()
    }

    pub fn render(&self) -> String {
        let mut out = format!("# {}\n", super::GENERATED);
        for (&symbol, (value, _)) in &self.symbols {
            match value {
                Value::BuiltIn => writeln!(out, "CONFIG_{symbol}=y"),
                Value::Module => writeln!(out, "CONFIG_{symbol}=m"),
                Value::Disabled => writeln!(out, "# CONFIG_{symbol} is not set"),
                Value::Number(value) => writeln!(out, "CONFIG_{symbol}={value}"),
            }
            .unwrap();
        }
        out
    }
}
