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

//! Stage 8 (optional): hand the assembled `dist/` tree off to Yocto/bitbake.
//!
//! There is no in-repo Yocto layer to match conventions against, so this stage is
//! deliberately thin and decoupled: either stage `dist/` under a recipe's
//! `files/` directory (for `SRC_URI`), or invoke `bitbake` on a recipe.

use std::path::{Path, PathBuf};

use thiserror::Error;
use tokio::process::Command;

use crate::compile::utils::run_command;
use crate::progress::BuildReporter;

use super::dist::{DistAssemblyError, copy_dir_recursive};

/// What to do with the assembled `dist/` tree.
#[derive(Debug, Clone)]
pub enum BitbakeAction {
    /// Copy `dist/` under a recipe's `files/` directory so a `SRC_URI` picks it up.
    CopyIntoRecipe {
        /// The recipe's `files/` directory to stage into.
        recipe_files_dir: PathBuf,
    },
    /// Invoke `bitbake <recipe>` in a Yocto build directory.
    InvokeBitbake {
        /// The Yocto build directory (where `bitbake` is run).
        build_dir: PathBuf,
        /// The recipe to build.
        recipe: String,
        /// When set, resolve and report the `bitbake` command without running it.
        ///
        /// This supports splitting the build across machines: the Consortium
        /// build assembles `dist/` on one host, and the actual `bitbake` runs on
        /// a separate Yocto host that need not have the artifacts locally yet. The
        /// stage succeeds without requiring `bitbake` on the local PATH.
        dry_run: bool,
    },
}

/// Error type for the bitbake hand-off.
#[derive(Error, Debug)]
pub enum BitbakeError {
    /// Staging `dist/` into the recipe failed.
    #[error(transparent)]
    Copy(#[from] DistAssemblyError),

    /// `bitbake` was not found on PATH.
    #[error("`bitbake` not found on PATH; source a Yocto build environment first")]
    BitbakeNotFound,

    /// `bitbake` exited non-zero.
    #[error("bitbake failed: {0}")]
    Failed(String),

    /// Writing the generated `.bb` recipe failed.
    #[error("failed to write generated recipe {path}: {source}")]
    RecipeWrite {
        /// The recipe path being written.
        path: String,
        /// The underlying I/O error.
        source: std::io::Error,
    },
}

pub use consortium_cfg::emit::bsp::RecipeSpec;

/// Renders and writes `spec`'s recipe to `<dist_root>/<recipe_name>.bb`,
/// returning the written path. Placing it at the `dist/` root lets the recipe's
/// `${THISDIR}`-relative `SRC_URI` reach the staged artifact subdirectories.
pub async fn write_recipe(dist_root: &Path, spec: &RecipeSpec) -> Result<PathBuf, BitbakeError> {
    let path = dist_root.join(format!("{}.bb", spec.recipe_name));
    tokio::fs::write(&path, spec.file().render())
        .await
        .map_err(|source| BitbakeError::RecipeWrite {
            path: path.display().to_string(),
            source,
        })?;
    Ok(path)
}

/// Executes `action` against the assembled `dist_root`.
pub async fn run(action: &BitbakeAction, dist_root: &Path) -> Result<(), BitbakeError> {
    run_with_reporter(action, dist_root, None, None).await
}

/// Executes an action against the assembled dist root, streaming command output.
///
/// `recipe` is the install manifest used to emit a generated `.bb` on a dry-run
/// invoke; it is ignored for a real invoke or a copy-into-recipe action.
pub async fn run_with_reporter(
    action: &BitbakeAction,
    dist_root: &Path,
    recipe: Option<&RecipeSpec>,
    reporter: Option<&dyn BuildReporter>,
) -> Result<(), BitbakeError> {
    match action {
        BitbakeAction::CopyIntoRecipe { recipe_files_dir } => {
            copy_dir_recursive(dist_root, recipe_files_dir).await?;
            Ok(())
        }
        BitbakeAction::InvokeBitbake {
            build_dir,
            recipe: recipe_name,
            dry_run,
        } => {
            if *dry_run {
                // Emit the recipe and report the deferred command; the actual
                // build runs later, on the (possibly separate) Yocto host.
                if let Some(spec) = recipe {
                    let path = write_recipe(dist_root, spec).await?;
                    if let Some(reporter) = reporter {
                        reporter.command_output(&format!(
                            "[dry-run] wrote recipe {}\n",
                            path.display()
                        ));
                    }
                }
                if let Some(reporter) = reporter {
                    reporter.command_output(&format!(
                        "[dry-run] skipped `bitbake {recipe_name}` in {}\n",
                        build_dir.display()
                    ));
                }
                return Ok(());
            }
            invoke_bitbake_with("bitbake", build_dir, recipe_name, reporter).await
        }
    }
}

/// Invokes `program <recipe>` in `build_dir`. The `program` seam lets tests drive
/// the not-found path deterministically without touching the process PATH.
async fn invoke_bitbake_with(
    program: &str,
    build_dir: &Path,
    recipe: &str,
    reporter: Option<&dyn BuildReporter>,
) -> Result<(), BitbakeError> {
    let mut cmd = Command::new(program);
    cmd.arg(recipe).current_dir(build_dir);

    let status = run_command(&mut cmd, reporter)
        .await
        .map_err(|_| BitbakeError::BitbakeNotFound)?;

    if !status.success() {
        return Err(BitbakeError::Failed(format!(
            "`{program} {recipe}` exited with status: {status}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("consortium-bitbake-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch");
        dir
    }

    #[tokio::test]
    async fn copy_into_recipe_stages_dist_tree() {
        let base = scratch("copy");
        let dist = base.join("dist");
        std::fs::create_dir_all(dist.join("app")).unwrap();
        std::fs::write(dist.join("app").join("bin"), b"binary").unwrap();

        let recipe_files = base.join("recipe/files");
        run(
            &BitbakeAction::CopyIntoRecipe {
                recipe_files_dir: recipe_files.clone(),
            },
            &dist,
        )
        .await
        .expect("copy succeeds");

        assert_eq!(
            std::fs::read_to_string(recipe_files.join("app").join("bin")).unwrap(),
            "binary"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn invoke_bitbake_reports_not_found() {
        let base = scratch("notfound");
        let err = invoke_bitbake_with("consortium-not-a-real-bitbake", &base, "image", None)
            .await
            .expect_err("missing bitbake is an error");
        assert!(matches!(err, BitbakeError::BitbakeNotFound));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A recording reporter that captures `command_output` calls.
    #[derive(Default)]
    struct CapturingReporter {
        output: std::sync::Mutex<String>,
    }

    impl BuildReporter for CapturingReporter {
        fn step_started(&self, _step: crate::progress::BuildStep<'_>) {}
        fn step_succeeded(&self, _step: crate::progress::BuildStep<'_>) {}
        fn step_failed(&self, _step: crate::progress::BuildStep<'_>) {}
        fn command_output(&self, output: &str) {
            self.output.lock().unwrap().push_str(output);
        }
    }

    #[tokio::test]
    async fn dry_run_reports_command_without_invoking_bitbake() {
        let base = scratch("dryrun");
        let reporter = CapturingReporter::default();
        // The build_dir need not contain bitbake; a dry run must not spawn it.
        run_with_reporter(
            &BitbakeAction::InvokeBitbake {
                build_dir: base.join("yocto-build"),
                recipe: "consortium-image".to_string(),
                dry_run: true,
            },
            &base,
            None,
            Some(&reporter),
        )
        .await
        .expect("dry run succeeds without bitbake on PATH");

        let out = reporter.output.lock().unwrap().clone();
        assert!(out.contains("[dry-run]"), "output was: {out}");
        assert!(
            out.contains("bitbake consortium-image"),
            "output was: {out}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    fn full_spec() -> RecipeSpec {
        RecipeSpec {
            recipe_name: "meta-consortium".to_string(),
            deploy_root: "/opt/consortium".to_string(),
            app_bin: Some("melt-pot-app".to_string()),
            firmware: vec!["cm33.elf".to_string()],
            ta: Some("uuid.ta".to_string()),
            hmi: Some(consortium_cfg::emit::bsp::HmiAssets::Web),
            systemd_unit: Some("consortium-app.service".to_string()),
            uio: false,
        }
    }

    #[tokio::test]
    async fn dry_run_writes_recipe_and_skips_bitbake() {
        let base = scratch("recipe");
        let reporter = CapturingReporter::default();
        let spec = full_spec();

        run_with_reporter(
            &BitbakeAction::InvokeBitbake {
                build_dir: base.join("yocto-build"),
                recipe: "meta-consortium".to_string(),
                dry_run: true,
            },
            &base,
            Some(&spec),
            Some(&reporter),
        )
        .await
        .expect("dry run writes recipe without bitbake");

        // The recipe lands at the dist root, next to the staged subdirectories.
        let bb = base.join("meta-consortium.bb");
        assert!(bb.exists(), "recipe should be written");
        assert_eq!(
            std::fs::read_to_string(&bb).unwrap(),
            spec.file().render(),
            "written recipe matches the renderer"
        );

        let out = reporter.output.lock().unwrap().clone();
        assert!(out.contains("wrote recipe"), "output was: {out}");
        assert!(out.contains("skipped `bitbake"), "output was: {out}");
        let _ = std::fs::remove_dir_all(&base);
    }
}
