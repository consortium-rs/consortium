# SPDX-License-Identifier: Apache-2.0
"""Check production wait code and require specific counterexamples in a scratch tree."""

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CORE = Path("crates/consortium-core")
BELL = "bell/mod.rs"
MASK = "unsafe { hw.disarm_all(asserted) };"
REGISTER = "register(&self.signal.waker, cx.waker());"


def replace(source, old, new):
    if source.count(old) != 1:
        raise ValueError(f"Review loom seed, expected one occurrence of {old!r}")
    return source.replace(old, new)


def mutations(src):
    bell = (src / BELL).read_text()
    wait = (src / "wait.rs").read_text()
    gpio = (src / "gpio/mod.rs").read_text()

    start = wait.index("        match check(&*cx)?", wait.index("let armed ="))
    end = wait.index("        match armed {", start)
    yield (
        "NoRecheck",
        "publish_during_subscribe",
        "parked after lost edge",
        "wait.rs",
        wait[:start] + wait[end:],
    )

    for name, method, receiver, test, message in [
        (
            "AckOnArm",
            "arm",
            "this",
            "pending_before_arm",
            "arm consumed the pending signal",
        ),
        (
            "AckOnCancel",
            "disarm",
            "self",
            "cancel_during_ring",
            "cancel consumed the signal",
        ),
    ]:
        hw = f"{receiver}.bell.hw"
        op = f"unsafe {{ {hw}.{method}(line) }};"
        ack = f"if {hw}.raw_pending(line) {{ unsafe {{ {hw}.ack(line) }} }}"
        yield name, test, message, BELL, replace(bell, op, op + ack)

    no_mask = replace(bell, MASK, "")
    for name, code in [
        ("NoMask", no_mask),
        (
            "WakeFirst",
            replace(
                no_mask,
                "hw.waker(id).wake();",
                "hw.waker(id).wake(); serialized(|| { " + MASK + " });",
            ),
        ),
    ]:
        yield (
            name,
            "both_lines_masked_before_wake",
            "wake before masking all lines",
            BELL,
            code,
        )

    stale = replace(
        bell,
        "let asserted = serialized(|| {\n        let asserted = hw.asserted();",
        "let asserted = hw.asserted();\n    serialized(|| {",
    )
    yield (
        "StaleMask",
        "service_cannot_mask_a_new_wait",
        "stale service masked new wait",
        BELL,
        stale,
    )

    late = replace(gpio, REGISTER, "")
    late = replace(
        late,
        "        Poll::Pending\n    }\n}",
        REGISTER + "\n        Poll::Pending\n    }\n}",
    )
    yield (
        "LateGPIO",
        "gpio_wake_during_registration",
        "GPIO lost wake",
        "gpio/mod.rs",
        late,
    )


def run(workspace, *args):
    return subprocess.run(
        [
            "cargo",
            "test",
            "--locked",
            "--manifest-path",
            str(workspace / "Cargo.toml"),
            "-p",
            "consortium-core",
            "--features",
            "std,bell,gpio,loom",
            "--test",
            "loom_wait",
            "--",
            "--test-threads=1",
            *args,
        ],
        check=False,
        cwd=ROOT,
        env={
            **os.environ,
            "CARGO_ENCODED_RUSTFLAGS": "--cfg\x1floom",
            "CARGO_TERM_COLOR": "never",
            "CARGO_TARGET_DIR": str(ROOT / "target/formal-loom"),
        },
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )


def main():
    print("Checking wait paths with loom (preemption bound 2)", flush=True)
    good = run(ROOT)
    print(good.stdout, flush=True)
    if (
        good.returncode
        or "test result: ok." not in good.stdout
        or "test result: ok. 0 passed" in good.stdout
    ):
        sys.exit("Loom suite failed or did not run")

    # Keep Cargo's workspace membership and lockfile. Only the copied core
    # sources are writable by the mutation loop. Never patch the checkout.
    with tempfile.TemporaryDirectory() as tmp:
        scratch = Path(tmp)
        for name in ["Cargo.toml", "Cargo.lock"]:
            shutil.copy(ROOT / name, scratch / name)
        (scratch / "examples").symlink_to(ROOT / "examples")
        shutil.copytree(ROOT / CORE, scratch / CORE)
        for crate in (ROOT / "crates").iterdir():
            if crate.is_dir() and crate != ROOT / CORE:
                (scratch / "crates" / crate.name).symlink_to(crate)

        for name, test, message, file, code in mutations(ROOT / CORE / "src"):
            path = scratch / CORE / "src" / file
            path.write_text(code)
            result = run(scratch, "--exact", test)
            shutil.copyfile(ROOT / CORE / "src" / file, path)
            if (
                result.returncode != 101
                or f"test {test} ... FAILED" not in result.stdout
                or message not in result.stdout
            ):
                print(result.stdout)
                sys.exit(f"{name}: expected {test} to fail with {message!r}")
            print(f"{name}: detected by {test}", flush=True)


if __name__ == "__main__":
    main()
