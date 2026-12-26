# SPDX-License-Identifier: Apache-2.0
"""Require every framing proof and the two COM-C2.5 counterexamples."""

import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PROOFS = {
    "memory": ["slot_bounds"],
    "fdcan": ["reassembly_step", "classic_round_trip", "fd_round_trip"],
    "uart": [
        "deframer_step",
        "arbitrary_decode",
        "uart_round_trip",
        "uart_wrapper_round_trip",
    ],
}


def verify(workspace, transport, harness=None, failure=None):
    crate = f"consortium-ipc-{transport}"
    print(f"Checking {crate} ({harness or 'all proofs'})", flush=True)
    cmd = [
        "cargo",
        "kani",
        "-Z",
        "stubbing",
        "--lib",
        "--no-default-features",
        "-p",
        crate,
    ]
    if harness:
        cmd.extend(["--harness", harness])
    run = subprocess.run(
        cmd,
        cwd=workspace,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        check=False,
    )
    log = run.stdout
    for line in log.splitlines():
        if line.startswith(
            ("Checking harness", "Verification Time:", "Complete -", "Failed Checks:")
        ):
            print(line, flush=True)
    if failure:
        if (
            run.returncode != 0
            and f"::proofs::{harness}..." in log
            and "VERIFICATION:- FAILED" in log
            and any(
                line.startswith("Failed Checks:") and failure in line
                for line in log.splitlines()
            )
            and "unwinding assertion loop" not in log
        ):
            return
    else:
        expected = PROOFS[transport]
        if (
            run.returncode == 0
            and all(f"::proofs::{name}..." in log for name in expected)
            and log.count("VERIFICATION:- SUCCESSFUL") >= len(expected)
        ):
            return
    print(log)
    sys.exit(f"Unexpected verification result for {crate}")


def main():
    # Keep the larger solvers within the Linux image's 8 GiB memory budget.
    with ThreadPoolExecutor(max_workers=2) as pool:
        checks = [pool.submit(verify, ROOT, transport) for transport in PROOFS]
        for check in checks:
            check.result()

    # Change only private copies of the two crates. Reuse the workspace lock.
    with tempfile.TemporaryDirectory() as tmp:
        scratch = Path(tmp)
        for name in ["Cargo.toml", "Cargo.lock"]:
            shutil.copy(ROOT / name, scratch / name)
        (scratch / "examples").symlink_to(ROOT / "examples")
        (scratch / "crates").mkdir()
        for crate in (ROOT / "crates").iterdir():
            dest = scratch / "crates" / crate.name
            if crate.name in ("consortium-ipc-uart", "consortium-ipc-fdcan"):
                shutil.copytree(crate, dest)
            elif crate.is_dir():
                dest.symlink_to(crate)

        for transport, harness, old, new, failure in [
            (
                "uart",
                "deframer_step",
                "self.len == acc.len()",
                "self.len > acc.len()",
                "index out of bounds",
            ),
            (
                "fdcan",
                "reassembly_step",
                "if low != next_seq {",
                "if false {",
                "sequence gap accepted",
            ),
        ]:
            path = scratch / f"crates/consortium-ipc-{transport}/src/frame.rs"
            source = path.read_text()
            if source.count(old) != 1:
                sys.exit(f"Review Kani seed for {harness}")
            path.write_text(source.replace(old, new))
            verify(scratch, transport, harness, failure)


if __name__ == "__main__":
    main()
