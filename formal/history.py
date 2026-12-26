# SPDX-License-Identifier: Apache-2.0
"""Generate the revision columns of the evidence table from the actual checkout."""

import subprocess

MEMORY = "crates/consortium-ipc-memory"
CORE = "crates/consortium-core"
WAIT = [
    CORE,
    "crates/consortium-runtime-app/src/irq.rs",
    "crates/consortium-runtime-app/src/uio.rs",
]
SCOPES = {
    "COM-C2.1": [MEMORY, "formal/tla", "formal/check.sh", "formal/tlc"],
    "COM-C2.2": [*WAIT, MEMORY, "formal/tla", "formal/check.sh", "formal/tlc"],
    "COM-C2.3": [MEMORY, "formal/litmus", "formal/herd.sh"],
    "COM-C2.4": [CORE, "formal/loom.py"],
    "COM-C2.5": [
        MEMORY,
        "crates/consortium-ipc-uart",
        "crates/consortium-ipc-fdcan",
        "crates/consortium-ipc-can",
        "formal/kani.py",
        "formal/kani.sh",
    ],
    "COM-C2.6": [
        "formal/drift.py",
        "formal/test_drift.py",
        "formal/history.py",
        ".github/workflows/formal.yml",
        "justfile",
    ],
    "COM-C2.7": [MEMORY, "formal/stateright", "formal/stateright.sh"],
}


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


print("| Check | Last change | Commit | Working tree |")
print("| --- | --- | --- | --- |")
for check, paths in SCOPES.items():
    change = git("log", "-1", "--format=%cs | %H", "--", *paths)
    dirty = git("status", "--porcelain", "--", *paths)
    print(f"| {check} | {change or '— | —'} | {'modified' if dirty else 'clean'} |")
