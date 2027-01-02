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

use std::{fs, path::Path};

use consortium_cfg::pipeline::compile_for_linux;

#[test]
fn diagnostic_ui() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/diag");
    let mut cases: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    cases.sort();
    assert!(!cases.is_empty());
    for case in cases {
        let manifest = case.join("Consortium.toml");
        let source = fs::read_to_string(&manifest).unwrap();
        let name = case.file_name().unwrap().to_str().unwrap();
        let display_path = format!("{name}/Consortium.toml");
        let linux = case.join("linux");
        let actual = compile_for_linux(
            &source,
            Path::new(&display_path),
            linux.is_dir().then_some(linux.as_path()),
        )
        .unwrap_err()
        .to_string()
        .replace(&format!("{}/", root.display()), "");
        if name.starts_with("cfg") {
            let code = name.to_ascii_uppercase();
            let first_error = actual.lines().find(|line| line.starts_with("error["));
            assert!(
                first_error.is_some_and(|line| line.starts_with(&format!("error[{code}]"))),
                "{actual}"
            );
        }
        let stderr = case.join("stderr");
        if std::env::var_os("UPDATE_DIAGNOSTICS").is_some() {
            fs::write(&stderr, format!("{actual}\n")).unwrap();
        } else {
            let expected = fs::read_to_string(&stderr).unwrap();
            assert_eq!(
                actual,
                expected.trim_end().replace("\r\n", "\n"),
                "{}",
                manifest.display(),
            );
        }
    }
}
