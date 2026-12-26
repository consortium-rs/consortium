# SPDX-License-Identifier: Apache-2.0
"""Cross-check action references against adjacent Rust function declarations."""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ACTIONS = {
    "Memory": "PrimaryStep SecondaryStep Restart Send Receive AckSender AckReceiver AckIRQ",
    "Wait": "Publish Notify Stray Cancel Task IRQ",
    "Line": "Ring DropLine PollLine Service",
}


def check(root):
    expected = set()
    sources = set()
    for module, actions in ACTIONS.items():
        model = (root / f"formal/tla/{module}.tla").read_text()
        for action in actions.split():
            name = f"{module}.{action}"
            links = re.findall(
                rf"^\\\* Rust: (.+)\n{action}(?:\([^)]*\))? ==", model, re.MULTILINE
            )
            if len(links) != 1:
                raise ValueError(f"Missing or duplicate action mapping for {name}")
            for target in links[0].split():
                source, function = target.split(":")
                sources.add(source)
                expected.add((name, source, function))

    actual = set()
    for source in sources:
        crate, file = source.split("/", 1)
        path = root / f"crates/consortium-{crate}/src/{file}.rs"
        for names, function in re.findall(
            r"^ *// TLA: (.+)\n *(?:pub(?:\(crate\))? )?(?:async |unsafe )?fn (\w+)",
            path.read_text(),
            re.MULTILINE,
        ):
            for name in names.split():
                actual.add((name, source, function))
    if expected != actual:
        raise ValueError(
            f"Missing Rust links {expected - actual}, stale links {actual - expected}"
        )
    print(f"Checked {len(actual)} action-to-function links")


if __name__ == "__main__":
    check(ROOT)
