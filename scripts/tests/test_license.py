# Copyright 2026 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

"""Exercise the license recipe's file selection in an isolated checkout."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "license.py"


class LicenseTests(unittest.TestCase):
    def test_only_sources_and_runners_are_selected(self):
        included = {
            "Cargo.toml",
            "crates/demo/src/lib.rs",
            "crates/consortium-cfg/tests/diag.rs",
            "crates/consortium-cfg/tests/ui.rs",
            "crates/demo/tests/pin_trybuild.rs",
            "scripts/tests/test_release_scripts.py",
            "examples/new app/src/main.rs",
        }
        excluded = {
            "Cargo.lock",
            "pnpm-lock.yaml",
            "examples/demo/bun.lock",
            "scripts/uv.lock",
            "submodules/peer/main.c",
            "references/board/driver.h",
            "docs/book/book/index.html",
            "docs/landing/src/snippets/demo.rs",
            "crates/cogcore-sys/vendor/include/cog.h",
            "crates/cogcore-sys/src/bindings_pregenerated.rs",
            "crates/consortium-cfg/tests/diag/cfg0001/Consortium.toml",
            "crates/consortium-cfg/tests/ui/linux/example.rs",
            "crates/demo/tests/fixture/src/main.rs",
            "crates/demo/tests/ui/pass/example.rs",
            "crates/consortium-data/database/chip/example.yaml",
            "crates/consortium-pac-imx9/src/peripherals/adc.rs",
            "crates/consortium-hal-imx9/src/peripherals/imx93.rs",
            "examples/demo/src/consortium.gen.rs",
            "examples/demo/node_modules/tool/main.js",
            "examples/demo/target/build/output.rs",
            "scripts/.venv/lib/module.py",
        }
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            for name in included | excluded:
                path = root / name
                path.parent.mkdir(exist_ok=True, parents=True)
                path.touch()
            (root / ".gitignore").write_text("scratch.py\n")
            (root / "scripts/scratch.py").touch()
            (root / "scripts/link.py").symlink_to("scratch.py")
            subprocess.run(["git", "add", "crates"], cwd=root, check=True)
            preview = subprocess.check_output(
                [sys.executable, SCRIPT, "--list"], cwd=root, text=True
            )
            self.assertEqual(preview.splitlines(), sorted(included))
