# Copyright 2026-2027 Ethan Wu
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#
# SPDX-License-Identifier: Apache-2.0

from __future__ import annotations

import importlib.util
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


def load_script(name: str):
    path = Path(__file__).parents[1] / f"{name}.py"
    spec = importlib.util.spec_from_file_location(f"test_{name}_module", path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


publish = load_script("publish")
release = load_script("release")
update_rust = load_script("update_rust")


class FakeRegistry:
    def __init__(self, versions):
        self._versions = versions

    def versions(self, _name):
        return self._versions


class PublishTests(unittest.TestCase):
    def test_semver_orders_prereleases_before_releases(self):
        self.assertLess(
            publish.SemVer.parse("1.0.0-rc.1"), publish.SemVer.parse("1.0.0")
        )
        self.assertLess(
            publish.SemVer.parse("1.0.0-1"), publish.SemVer.parse("1.0.0-alpha")
        )

    def test_classifies_new_update_skip_and_stale(self):
        cases = [
            (None, "new"),
            (["0.9.0"], "update"),
            (["1.0.0"], "skip"),
        ]
        for versions, expected in cases:
            package = publish.Package("demo", "1.0.0", Path("Cargo.toml"))
            publish.classify(package, FakeRegistry(versions))
            self.assertEqual(package.mode, expected)

        package = publish.Package("demo", "1.0.0", Path("Cargo.toml"))
        with self.assertRaises(RuntimeError):
            publish.classify(package, FakeRegistry(["1.0.0", "1.1.0"]))

    def test_rate_limit_scopes_are_independent(self):
        new = publish.TokenBucket("new", 1, 600, tokens=0, updated_at=100)
        update = publish.TokenBucket("update", 30, 60, tokens=30, updated_at=100)
        self.assertEqual(new.seconds_until_token(now=100), 600)
        self.assertEqual(update.seconds_until_token(now=100), 0)

    def test_scheduler_uses_another_scope_instead_of_waiting(self):
        now = publish.time.monotonic()
        buckets = {
            "new": publish.TokenBucket("new", 5, 600, tokens=0, updated_at=now),
            "update": publish.TokenBucket("update", 30, 60, tokens=30, updated_at=now),
        }
        new = publish.Package("a-new", "1.0.0", Path("new"), mode="new")
        update = publish.Package("z-update", "1.0.0", Path("update"), mode="update")
        chosen = publish.choose_next_task({new.name: new, update.name: update}, buckets)
        self.assertEqual(chosen.name, "z-update")

    def test_topological_order(self):
        leaf = publish.Package("leaf", "1.0.0", Path("leaf"))
        root = publish.Package("root", "1.0.0", Path("root"), dependencies={"leaf"})
        self.assertEqual(
            [item.name for item in publish.topological_order([root, leaf])],
            ["leaf", "root"],
        )

    @staticmethod
    def buckets(new: float, update: float) -> dict[str, publish.TokenBucket]:
        now = publish.time.monotonic()
        return {
            "new": publish.TokenBucket("new", 5, 600, tokens=new, updated_at=now),
            "update": publish.TokenBucket(
                "update", 30, 60, tokens=update, updated_at=now
            ),
        }

    @staticmethod
    def pending(
        *items: tuple[str, str, set[str]],
    ) -> dict[str, publish.Package]:
        return {
            name: publish.Package(
                name, "1.0.0", Path(name), dependencies=dependencies, mode=mode
            )
            for name, mode, dependencies in items
        }

    def test_new_crates_go_first_after_the_updates_they_need(self):
        pending = self.pending(
            ("a-unrelated", "update", set()),
            ("core", "update", {"macros"}),
            ("macros", "update", set()),
            ("z-new", "new", {"core"}),
            ("cli", "update", {"z-new"}),
        )
        order = []
        while pending:
            chosen = publish.choose_next_task(pending, self.buckets(5, 30))
            order.append(chosen.name)
            del pending[chosen.name]
        self.assertEqual(order, ["macros", "core", "z-new", "a-unrelated", "cli"])

    def test_new_crate_that_unblocks_the_most_goes_first(self):
        pending = self.pending(
            ("a-new", "new", set()),
            ("b-new", "new", set()),
            ("cfg", "update", {"b-new"}),
        )
        chosen = publish.choose_next_task(pending, self.buckets(5, 30))
        self.assertEqual(chosen.name, "b-new")

    def test_new_crate_runs_while_updates_wait(self):
        pending = self.pending(("a-update", "update", set()), ("z-new", "new", set()))
        chosen = publish.choose_next_task(pending, self.buckets(1, 0))
        self.assertEqual(chosen.name, "z-new")

    def test_deferred_bucket_waits_as_long_as_the_registry_asked(self):
        bucket = publish.TokenBucket("new", 5, 600)
        bucket.defer(1500)
        now = bucket.updated_at
        self.assertAlmostEqual(bucket.seconds_until_token(now), 1500)
        self.assertAlmostEqual(bucket.seconds_until_token(now + 1500), 0)

    def test_refused_publish_lets_the_other_kind_continue(self):
        choose = publish.choose_next_task
        for refused, other in [("new", "update"), ("update", "new")]:
            packages = list(
                self.pending(
                    ("a", refused, set()), ("b", other, set()), ("c", other, {"b"})
                ).values()
            )
            attempts: list[str] = []
            clock = [1000.0]

            def upload(_workspace, package, _dry_run, attempts=attempts):
                attempts.append(package.name)
                if package.name == "a" and attempts.count("a") == 1:
                    return False, "error: 429, retry after: 900"
                return True, ""

            def sleep(seconds, clock=clock):
                clock[0] += seconds

            with (
                patch.object(publish.time, "monotonic", lambda clock=clock: clock[0]),
                patch.object(publish.time, "sleep", side_effect=sleep) as slept,
                patch.object(publish.sys, "argv", ["publish.py"]),
                patch.object(publish, "discover_packages", return_value=packages),
                patch.object(publish, "classify"),
                patch.object(publish, "wait_for_dependencies"),
                patch.object(publish, "cargo_publish", side_effect=upload),
                patch.object(
                    publish,
                    "choose_next_task",
                    side_effect=lambda pending, buckets, attempts=attempts: (
                        choose(pending, buckets) if attempts else pending["a"]
                    ),
                ),
            ):
                self.assertEqual(publish.main(), 0)
            self.assertEqual(attempts, ["a", "b", "c", "a"])
            slept.assert_called_once()
            self.assertGreaterEqual(clock[0], 1900)

    def test_macos_publish_verifies_in_linux_then_uploads_on_host(self):
        package = publish.Package("demo", "1.0.0", Path("Cargo.toml"))
        completed = subprocess.CompletedProcess([], 0, stdout="", stderr="")
        with (
            patch.object(publish.sys, "platform", "darwin"),
            patch.object(publish.subprocess, "run", return_value=completed) as run,
        ):
            ok, _output = publish.cargo_publish(Path("."), package, dry_run=False)

        self.assertTrue(ok)
        self.assertEqual(
            run.call_args_list[0].args[0],
            [
                "just",
                "linux-full",
                "cargo publish --locked --package demo --dry-run",
            ],
        )
        self.assertEqual(
            run.call_args_list[1].args[0],
            [
                "cargo",
                "publish",
                "--locked",
                "--package",
                "demo",
                "--no-verify",
            ],
        )


class ReleaseTests(unittest.TestCase):
    def test_dirty_tree_requires_explicit_permission(self):
        with patch.object(release, "run", return_value=" M patched-header.h"):
            with self.assertRaisesRegex(RuntimeError, "--allow-dirty"):
                release.require_clean_tree(Path("."), allow_dirty=False)
            release.require_clean_tree(Path("."), allow_dirty=True)

    def test_github_login_falls_back_when_gh_is_unavailable(self):
        commit = release.Commit(
            "a" * 40,
            "Contributor",
            "123+developer@users.noreply.github.com",
            "fix: example",
        )
        with patch.object(release.shutil, "which", return_value=None):
            login = release.github_login(Path("."), "owner/repo", commit, {})
        self.assertEqual(login, "developer")

    def test_macos_rust_recipe_runs_in_linux(self):
        with (
            patch.object(release.sys, "platform", "darwin"),
            patch.object(release, "run") as run,
        ):
            release.run_rust_recipe("cargo-lint")
        run.assert_called_once_with(
            "just",
            "linux-full",
            "just cargo-lint",
            cwd=release.ROOT,
            dry_run=False,
        )

    def test_release_formats_generated_versions_before_linting(self):
        events = []
        with (
            patch.object(
                release,
                "apply_release_fixes",
                side_effect=lambda: events.append("fix"),
            ),
            patch.object(
                release,
                "update_all_manifests",
                side_effect=lambda _root, _version: events.append("version") or [],
            ),
            patch.object(
                release,
                "regenerate_lockfiles",
                side_effect=lambda _root, dry_run: events.append("locks"),
            ),
            patch.object(
                release,
                "format_release_files",
                side_effect=lambda: events.append("format"),
            ),
            patch.object(
                release,
                "run_release_linters",
                side_effect=lambda: events.append("lint"),
            ),
        ):
            release.prepare_release("0.2.0")
        self.assertEqual(events, ["fix", "version", "locks", "format", "lint"])

    def test_default_bump_before_and_after_one_point_zero(self):
        zero = release.Version.parse("0.4.2")
        stable = release.Version.parse("1.4.2")
        self.assertEqual(zero.default_component(), "patch")
        self.assertEqual(str(zero.bump("patch")), "0.4.3")
        self.assertEqual(stable.default_component(), "minor")
        self.assertEqual(str(stable.bump("minor")), "1.5.0")

    def test_updates_workspace_and_local_dependency_versions(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            dependency = root / "crates" / "dependency"
            consumer = root / "crates" / "consumer"
            dependency.mkdir(parents=True)
            consumer.mkdir(parents=True)
            (root / "examples").mkdir()
            (root / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["crates/*"]\n\n'
                '[workspace.package]\nversion = "0.1.0"\n'
            )
            (dependency / "Cargo.toml").write_text(
                '[package]\nname = "dependency"\nversion.workspace = true\n'
            )
            (consumer / "Cargo.toml").write_text(
                '[package]\nname = "consumer"\nversion = "0.1.0"\n\n'
                "[dependencies]\n"
                'dependency = { path = "../dependency", version = "^0.1" }\n\n'
                '# dependency = { path = "../dependency" }\n\n'
                "[dev-dependencies]\n"
                'dependency = { path = "../dependency" }\n\n'
                "[target.'cfg(unix)'.dependencies]\n"
                'cogcore-sys = "0.8.0"\n'
                'dependency = { features = ["std"], path = "../dependency" }\n'
            )

            release.update_cargo_versions(root, "0.2.0")

            self.assertIn('version = "0.2.0"', (root / "Cargo.toml").read_text())
            consumer_text = (consumer / "Cargo.toml").read_text()
            self.assertIn('version = "0.2.0"', consumer_text)
            self.assertIn('dependency = { path = "../dependency" }', consumer_text)
            self.assertIn('# dependency = { path = "../dependency" }', consumer_text)
            self.assertIn('cogcore-sys = "0.8.0"', consumer_text)
            consumer_document = release.tomlkit.parse(consumer_text)
            self.assertEqual(
                consumer_document["target"]["cfg(unix)"]["dependencies"]["dependency"][
                    "version"
                ],
                "0.2.0",
            )

    def test_release_notes_categorize_conventional_commits(self):
        commits = [
            release.Commit("a" * 40, "Dev", "dev@example.com", "feat(ipc): connect"),
            release.Commit("b" * 40, "Dev", "dev@example.com", "unusual subject"),
        ]
        with (
            patch.object(release, "last_release_tag", return_value="v0.1.0"),
            patch.object(release, "commits_since", return_value=commits),
            patch.object(release, "github_login", return_value="developer"),
        ):
            notes = release.release_notes(Path("."), "owner/repo", "0.2.0")
        self.assertIn("# Features", notes)
        self.assertIn("- [ipc] [aaaaaaa] by @developer: connect", notes)
        self.assertIn("# Other contributions", notes)

    def test_github_release_is_created_as_a_draft(self):
        notes_path = Path("release-notes.md")
        with patch.object(release, "run") as run:
            release.create_draft_release("v0.2.0", "0.2.0", notes_path)
        run.assert_called_once_with(
            "gh",
            "release",
            "create",
            "v0.2.0",
            "--title",
            "0.2.0",
            "--notes-file",
            str(notes_path),
            "--verify-tag",
            "--draft",
            cwd=release.ROOT,
        )

    def test_release_workflow_has_required_matrix(self):
        root = Path(__file__).parents[2]
        workflow = root / ".github" / "workflows" / "release-build.yml"
        release.validate_release_workflow(workflow)
        release.validate_binstall_manifest(
            root / "crates" / "consortium-cli" / "Cargo.toml"
        )

    def test_release_workflow_requires_publish_repository_context(self):
        root = Path(__file__).parents[2]
        workflow = root / ".github" / "workflows" / "release-build.yml"
        without_repository = workflow.read_text().replace(
            "          GH_REPO: ${{ github.repository }}\n", ""
        )
        with tempfile.TemporaryDirectory() as directory:
            test_workflow = Path(directory) / "release-build.yml"
            test_workflow.write_text(without_repository)
            with self.assertRaisesRegex(RuntimeError, "repository context"):
                release.validate_release_workflow(test_workflow)


class UpdateRustTests(unittest.TestCase):
    def test_rustup_check_reports_newest_stable(self):
        output = (
            "stable-aarch64-apple-darwin - update available: "
            "1.98.1 (aaaaaaaaa 2026-09-03) -> 1.99.0 (b940084d7 2026-09-28)\n"
            "nightly-aarch64-apple-darwin - up to date: 1.101.0-nightly\n"
        )
        self.assertEqual(
            update_rust.parse_rustup_check(output), update_rust.Version(1, 99, 0)
        )
        self.assertIsNone(update_rust.parse_rustup_check("rustup - up to date"))

    def test_rewrite_channel_preserves_the_rest_of_the_file(self):
        text = '[toolchain]\nchannel = "1.98.1"\ntargets = [\n  "a",\n]\n'
        rewritten = update_rust.rewrite_channel(text, update_rust.Version(1, 99, 0))
        self.assertEqual(rewritten, text.replace("1.98.1", "1.99.0"))

    def test_host_recipes_expand_to_distinct_rust_commands(self):
        commands = update_rust.expand_recipes(update_rust.TEST_RECIPES)
        self.assertTrue(commands)
        self.assertEqual(len(commands), len(set(commands)))
        for command in commands:
            self.assertTrue(
                command.startswith(("cargo test ", "cargo check ")), command
            )
        for subset in ("tee", "hmi"):
            focused = update_rust.expand_recipes((f"test-expansion-{subset}-host",))
            self.assertTrue(focused)
            self.assertTrue(set(focused).issubset(commands))
        update_rust.test_script(commands, update_rust.STRICT_ENV)

    def test_test_output_is_split_per_command(self):
        commands = ["cargo test -p a", "cargo test -p b", "cargo test -p c"]
        script = update_rust.test_script(commands, {"INSTA_UPDATE": "no"})
        self.assertIn("env INSTA_UPDATE=no cargo test --no-fail-fast -p a", script)
        output = "\n".join(
            [
                update_rust.CMD_MARK + "cargo test --no-fail-fast -p a",
                "test ok_test ... ok",
                "test tests/ui/fail/x.rs ... mismatch",
                "test snap::case ... FAILED",
                update_rust.STATUS_MARK + "101",
                update_rust.CMD_MARK + "cargo test --no-fail-fast -p b",
                update_rust.STATUS_MARK + "0",
                update_rust.CMD_MARK + "cargo test --no-fail-fast -p c",
                "error: could not compile `c`",
                update_rust.STATUS_MARK + "101",
            ]
        )
        run = update_rust.parse_test_output(output)
        self.assertEqual(
            run.failures,
            {
                "cargo test --no-fail-fast -p a :: tests/ui/fail/x.rs",
                "cargo test --no-fail-fast -p a :: snap::case",
                "cargo test --no-fail-fast -p c :: <build>",
            },
        )

    def test_test_script_rejects_unquotable_commands(self):
        with self.assertRaises(ValueError):
            update_rust.test_script(["cargo test -p '$x'"], {})

    def test_release_notes_cover_the_half_open_range(self):
        releases = (
            "Version 1.99.0 (2026-10-01)\n===\nnew\n\n"
            "Version 1.98.1 (2026-09-03)\n===\npatch\n\n"
            "Version 1.98.0 (2026-08-20)\n===\nold\n"
        )
        notes = update_rust.rust_release_notes(
            releases, update_rust.Version(1, 98, 0), update_rust.Version(1, 99, 0)
        )
        self.assertIn("1.99.0", notes)
        self.assertIn("1.98.1", notes)
        self.assertNotIn("old", notes)

        clippy = "## Rust 1.99\n\nlints99\n\n## Rust 1.98\n\nlints98\n"
        self.assertEqual(
            update_rust.clippy_release_notes(
                clippy, update_rust.Version(1, 98, 1), update_rust.Version(1, 99, 0)
            ),
            "## Rust 1.99\n\nlints99",
        )
        self.assertEqual(
            update_rust.clippy_release_notes(
                clippy, update_rust.Version(1, 98, 0), update_rust.Version(1, 98, 1)
            ),
            "",
        )


if __name__ == "__main__":
    unittest.main()
