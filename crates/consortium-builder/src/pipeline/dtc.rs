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

//! Compile preprocessed device-tree wrappers with dtc.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

use thiserror::Error;
use tokio::{io::AsyncWriteExt as _, process::Command};

#[derive(Error, Debug)]
pub enum DtcError {
    #[error("device-tree compile I/O error at {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("`dtc` not found on PATH; install the device-tree compiler to build `.dtb`s")]
    DtcNotFound,
    #[error("device tree {name} failed to compile:\n{message}")]
    Compile { name: String, message: String },
}

/// Compiles a preprocessed wrapper to its sibling DTB.
pub async fn compile_device_tree(wrapper: &Path, preprocessed: &[u8]) -> Result<PathBuf, DtcError> {
    let io = |path: &Path, source| DtcError::Io {
        path: path.display().to_string(),
        source,
    };
    let mut child = Command::new("dtc")
        .args(["-@", "-I", "dts", "-O", "dtb", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                DtcError::DtcNotFound
            } else {
                io(wrapper, error)
            }
        })?;
    let mut stdin = child.stdin.take().expect("dtc stdin is piped");
    let (input, result) = tokio::join!(
        async move { stdin.write_all(preprocessed).await },
        child.wait_with_output()
    );
    let result = result.map_err(|error| io(wrapper, error))?;
    if !result.status.success() {
        return Err(DtcError::Compile {
            name: wrapper.display().to_string(),
            message: String::from_utf8_lossy(&result.stderr).into_owned(),
        });
    }
    input.map_err(|error| io(wrapper, error))?;
    let out = wrapper.with_extension("dtb");
    tokio::fs::write(&out, result.stdout)
        .await
        .map_err(|err| io(&out, err))?;
    Ok(out)
}
