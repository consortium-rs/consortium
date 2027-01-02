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

//! Schema 1 read-only views. Only these projections accept incomplete graphs.
pub mod clocks;
mod pinout;
mod resources;

use crate::{
    Inspection,
    diag::{Diagnostic, Level},
    ir::{Grant, Owner, Reason},
    source::{ManifestPath, Origin, SourceMap},
};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Copy)]
pub enum View {
    Clocks,
    Pinout,
    Resources,
}

impl View {
    pub fn render(
        self,
        inspection: &Inspection,
        src: &str,
        linux: Option<&Path>,
    ) -> Result<Value, String> {
        let ir = inspection.ir.as_ref();
        let diagnostics = &inspection.diagnostics;
        let (name, data) = match self {
            Self::Clocks => (
                "clocks",
                ir.map(|ir| clocks::ClockView::new(ir).json(linux)),
            ),
            Self::Resources => (
                "resources",
                ir.map(|ir| resources::grid(ir, diagnostics, linux)),
            ),
            Self::Pinout => (
                "pinout",
                ir.map(|ir| pinout::package(ir, diagnostics, linux))
                    .transpose()?,
            ),
        };
        let map = SourceMap::new(src);
        let diagnostics: Vec<_> = diagnostics
            .iter()
            .map(|d| diagnostic_json(d, &map, linux))
            .collect();
        Ok(
            json!({"schema":1,"chip":ir.map(|graph|&graph.target().chip),"view":name,"stage":inspection.stage,"diagnostics":diagnostics,"data":data}),
        )
    }
}

fn relative<'a>(file: &'a Path, linux: Option<&Path>) -> &'a Path {
    linux
        .and_then(|dir| file.strip_prefix(dir).ok())
        .unwrap_or_else(|| {
            if file.is_absolute() {
                file.file_name().map(Path::new).unwrap_or(Path::new(""))
            } else {
                file
            }
        })
}

fn diagnostic_json(d: &Diagnostic, map: &SourceMap, linux: Option<&Path>) -> Value {
    let level = match d.level {
        Level::Warning => "warning",
        Level::Error => "error",
        Level::Note => "note",
    };
    let labels: Vec<_> = d
        .labels
        .iter()
        .map(|l| {
            let mut v = match &l.origin {
                Origin::Manifest(p) => json!({"path":p,"range":map.span(p)}),
                Origin::Parse(span) => json!({"range":span}),
                Origin::External { file, line } => json!({"file":relative(file,linux),"line":line}),
            };
            v["primary"] = json!(l.primary);
            v["message"] = json!(l.message);
            v
        })
        .collect();
    let mut message = d.message.clone();
    for label in &d.labels {
        if let Origin::External { file, .. } = &label.origin
            && !file.as_os_str().is_empty()
        {
            message = message.replace(
                file.to_string_lossy().as_ref(),
                &relative(file, linux).to_string_lossy(),
            );
        }
    }
    json!({"code":d.code.as_str(),"level":level,"labels":labels,"message":message,"notes":d.notes,"help":d.help})
}

fn issues(path: &ManifestPath, diagnostics: &[Diagnostic]) -> Vec<usize> {
    diagnostics
        .iter()
        .enumerate()
        .filter_map(|(i, d)| {
            d.labels
                .iter()
                .any(|l| matches!(&l.origin,Origin::Manifest(p) if p.starts_with(path)))
                .then_some(i)
        })
        .collect()
}

fn owner(o: Owner) -> String {
    match o {
        Owner::Core(c) => c.to_string(),
        Owner::Platform(_) => "platform".into(),
        Owner::Bsp => "board".into(),
    }
}

fn grant_json(g: &Grant, linux: Option<&Path>) -> Value {
    let mut v = json!({"owner":owner(g.owner),"path":g.origin.path,"access":match g.access{crate::ir::Access::Ro=>"ro",crate::ir::Access::Rw=>"rw"}});
    if let Reason::Imported { file, line, node } = &g.origin.reason {
        v["board"] = json!({"file":relative(file,linux),"line":line,"node":node});
    }
    if let Owner::Platform(user) = g.owner {
        v["user"] = json!(format!("{user:?}"));
    }
    v
}
