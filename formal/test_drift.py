# SPDX-License-Identifier: Apache-2.0
"""Exercise stale function names and missing links without touching the checkout."""

import re
import tempfile
import unittest
from pathlib import Path

from formal.drift import ROOT, check


class DriftTest(unittest.TestCase):
    def test_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "formal/tla").mkdir(parents=True)
            for model in (ROOT / "formal/tla").glob("*.tla"):
                (root / "formal/tla" / model.name).write_text(model.read_text())
                for source in re.findall(r"([a-z0-9/-]+):\w+", model.read_text()):
                    crate, file = source.split("/", 1)
                    path = Path(f"crates/consortium-{crate}/src/{file}.rs")
                    (root / path).parent.mkdir(parents=True, exist_ok=True)
                    (root / path).write_text((ROOT / path).read_text())
            check(root)
            model = root / "formal/tla/Memory.tla"
            original = model.read_text()
            for old, new in [
                ("transport:connect", "transport:renamed"),
                ("PrimaryStep ==", "OpenerStep =="),
                ("descriptor:publish_descriptor", "descriptor:commit_descriptor"),
            ]:
                with self.subTest(old=old), self.assertRaises(ValueError):
                    model.write_text(original.replace(old, new, 1))
                    check(root)
            model.write_text(original)
            rust = root / "crates/consortium-ipc-memory/src/transport.rs"
            rust.write_text(rust.read_text().replace("fn connect(", "fn renamed(", 1))
            with self.assertRaisesRegex(ValueError, "PrimaryStep"):
                check(root)
