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

//! Exercise the same CLI protocol that endpoint build scripts use.

use consortium_builder::build_script::Generated;
use std::{fs, path::Path, process::Command};

fn generate(root: &Path, endpoint: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_csti"));
    cmd.current_dir(root)
        .env("CARGO", "no-cargo-in-generation")
        .args(["generate", "--endpoint-path", endpoint, "--format", "json"]);
    cmd
}

fn read(cmd: &mut Command) -> Generated {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn clean_project_concurrent_generation_and_invalidation() {
    let root = std::env::temp_dir().join(format!("csti-generate-{}", std::process::id()));
    let result = Command::new(env!("CARGO_BIN_EXE_csti"))
        .args(["new", "--chip", "mimx9352cvvxmab", "--name", "demo"])
        .arg(&root)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let (fw, app) = std::thread::scope(|scope| {
        let firmware = scope.spawn(|| read(&mut generate(&root, "mcu")));
        let app = read(&mut generate(&root, "app"));
        (firmware.join().unwrap(), app)
    });
    assert_eq!(fw.version, 1);
    assert_eq!(fw.out_dir.parent(), app.out_dir.parent());
    assert_eq!(fw.link_search.as_ref(), Some(&fw.out_dir));
    assert!(app.link_search.is_none());
    assert!(fw.out_dir.join("memory.x").is_file());
    assert!(!root.join("mcu/memory.x").exists());
    for side in ["app", "mcu"] {
        assert!(!root.join(side).join("src/consortium.gen.rs").exists());
        assert!(
            fs::read_to_string(root.join(side).join("build.rs"))
                .unwrap()
                .contains("build_script::configure()")
        );
        assert!(
            fs::read_to_string(root.join(side).join("src/main.rs"))
                .unwrap()
                .contains("::include_generated!()")
        );
    }
    let module = fw.out_dir.join("consortium.gen.rs");
    let mtime = fs::metadata(&module).unwrap().modified().unwrap();
    let memory = fw.out_dir.join("memory.x");
    fs::remove_file(&memory).unwrap();
    assert_eq!(read(&mut generate(&root, "mcu")).out_dir, fw.out_dir);
    assert!(memory.is_file());
    assert_eq!(fs::metadata(&module).unwrap().modified().unwrap(), mtime);

    let manifest = fs::read_to_string(root.join("Consortium.toml")).unwrap();
    fs::write(
        root.join("alternate.toml"),
        format!("{manifest}\n# alternate\n"),
    )
    .unwrap();
    let other = read(generate(&root, "mcu").args(["--manifest", "alternate.toml"]));
    assert_ne!(fw.out_dir, other.out_dir);
    assert!(module.exists());
    let invalid = generate(&root, "shared").output().unwrap();
    assert!(!invalid.status.success());
    assert!(invalid.stdout.is_empty());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("expected one Rust endpoint"));
    fs::remove_dir_all(root).unwrap();
}
