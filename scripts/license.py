# Copyright 2026 Ethan Wu
# SPDX-License-Identifier: Apache-2.0

"""Pass individual first-party source files to addlicense from the repository root."""

import argparse
import os
import subprocess
from pathlib import Path

SOURCE_SUFFIXES = {
    ".rs",
    ".py",
    ".sh",
    ".c",
    ".h",
    ".js",
    ".ts",
    ".tsx",
    ".css",
    ".html",
}
SKIP_DIRS = {
    ".venv",
    "book",
    "data",
    "database",
    "dist",
    "generated",
    "node_modules",
    "references",
    "snapshots",
    "submodules",
    "target",
    "vendor",
}


def eligible(path: Path) -> bool:
    if path.suffix not in SOURCE_SUFFIXES and path.name != "Cargo.toml":
        return False
    dirs = path.parts[:-1]
    if SKIP_DIRS.intersection(dirs):
        return False
    # Keep tests/diag.rs, tests/ui.rs and other runners. Their inputs live below them.
    if "tests" in dirs[:-1]:
        return False
    if len(dirs) >= 3 and dirs[1].startswith("consortium-pac-") and dirs[2] == "src":
        return False
    if path.match("crates/consortium-hal-*/src/peripherals/*.rs"):
        return False
    return path.name != "bindings_pregenerated.rs" and ".gen." not in path.name


def sources() -> list[Path]:
    # Git skips ignored build trees and does not descend into submodules.
    names = subprocess.check_output(
        [
            "git",
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            "Cargo.toml",
            "crates",
            "examples",
            "scripts",
        ]
    )
    paths = (Path(os.fsdecode(name)) for name in names.split(b"\0") if name)
    # A deleted tracked file can now be a directory. Never give addlicense a tree.
    return sorted(
        p
        for p in paths
        if eligible(p)
        and p.is_file()
        and not p.is_symlink()
        and not any(parent.is_symlink() for parent in p.parents)
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--list", action="store_true", help="preview eligible paths")
    args = parser.parse_args()
    paths = sources()
    if args.list:
        for path in paths:
            print(path)
        return

    for start in range(0, len(paths), 100):
        subprocess.run(
            [
                "addlicense",
                "-c",
                "Ethan Wu",
                "-y",
                "2026",
                "-l",
                "apache",
                "-s",
                *paths[start : start + 100],
            ],
            check=True,
        )


if __name__ == "__main__":
    main()
