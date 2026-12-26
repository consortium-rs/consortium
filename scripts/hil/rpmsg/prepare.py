# Copyright 2026 Ethan Wu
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

"""Generate isolated HIL endpoints from the matching melt-pot board profile."""

import argparse
import re
import shutil
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
BOARDS = {
    "stm32mp25": ("cm33", "ipcc1"),
    "imx93": ("cm33", "mu1"),
    "imx95": ("cm7", "mu7"),
}


def prepare(board, mode, index=0, devkit=None, output=None):
    core, block = BOARDS[board]
    source = ROOT / "examples/melt-pot" / board
    base = tomllib.loads((source / "Consortium.toml").read_text())
    profile = base["profile"]
    # The FRDM RPMsg boot image needs NXP's matching DTS, including its
    # eDMA restrictions. Mainline's base FRDM DTS lacks the M7 remoteproc.
    if board == "imx95" and devkit is None:
        devkit = "imx95-15x15-frdm-rpmsg"
    dest = (output or ROOT / "examples/rpmsg-hil") / board / mode
    dest.mkdir(parents=True, exist_ok=True)
    counter = mode in ("c-linux", "c-firmware")
    shared = "rpmsg-common" if counter else "melt-pot/shared"
    manifest = f"""[profile]
chip = "{profile["chip"]}"
devkit = "{devkit or profile["devkit"]}"
deploy_root = "/opt/consortium"
sysroot = "/"
workspace = "nested"
shared = "../../../../examples/{shared}"

[endpoints]
"""
    for side, party in [("app", "linux"), ("mcu", core)]:
        if (side == "app" and mode in ("tty", "c-linux")) or (
            side == "mcu" and mode in ("openamp", "c-firmware")
        ):
            continue
        manifest += f'{party} = "./{side}"\n'
        out = dest / side
        (out / "src").mkdir(parents=True, exist_ok=True)
        main = (
            ROOT / f"examples/rpmsg-{mode}/{side}/src/main.rs"
            if counter
            else HERE / f"{side}.rs"
        )
        shutil.copyfile(main, out / "src/main.rs")
        cargo = (source / side / "Cargo.toml").read_text()
        cargo = cargo.replace("../../../../crates/", "../../../../../crates/").replace(
            "../../shared", "../../../../../examples/melt-pot/shared"
        )
        cargo = re.sub(r"^melt-pot-.*-ta = .*\n", "", cargo, flags=re.MULTILINE)
        cargo = cargo.replace('  "trace",\n', "").replace('  "systick-trace",\n', "")
        extra = 'embassy-futures = "0.1"\n' if side == "mcu" else ""
        if mode != "memory":
            unix = ', features = ["unix"]' if side == "app" else ""
            extra += (
                'consortium-ipc-rpmsg = { path = "../../../../../crates/consortium-ipc-rpmsg"'
                + unix
                + " }\n"
            )
        if side == "mcu" and mode != "memory":
            cargo = cargo.replace('  "dbg",', '  "logger",')
        if mode == "debug":
            runtime = f"consortium-runtime-{side}"
            if side == "mcu":
                cargo = cargo.replace('  "logger",', '  "panic-handler",')
            if side == "app":
                cargo = cargo.replace(
                    runtime + " = { features",
                    runtime + " = { default-features=false, features",
                )
            start = cargo.index(
                "[", cargo.index("features =", cargo.index(runtime + " = {"))
            )
            cargo = (
                cargo[: start + 1]
                + ('"ipc-shm","macros",' if side == "app" else "")
                + '"dbg-rpmsg",'
                + cargo[start + 1 :]
            )
        cargo = cargo.replace("melt-pot-shared =", extra + "melt-pot-shared =")
        if counter:
            cargo = cargo.replace(f"melt-pot-{board}-{side}", f"rpmsg-counter-{side}")
            cargo = re.sub(
                r"^melt-pot-shared = .*",
                'rpmsg-common = { path = "../../../../../examples/rpmsg-common" }',
                cargo,
                flags=re.MULTILINE,
            )
            cargo = cargo.replace('  "logger",', '  "panic-handler",')
            cargo = cargo.replace('"rt-multi-thread"', '"time", "rt-multi-thread"')
        (out / "Cargo.toml").write_text("[workspace]\n" + cargo)
        if not (out / "Cargo.lock").exists():
            shutil.copyfile(ROOT / "Cargo.lock", out / "Cargo.lock")
        if side == "mcu":
            shutil.copytree(
                source / side / ".cargo", out / ".cargo", dirs_exist_ok=True
            )
        # On STM32MP2 melt-pot passes linker flags from build.rs. The i.MX
        # profiles already pass them through .cargo/config.toml.
        link = ""
        if board == "stm32mp25" and side == "mcu":
            link = "".join(
                f'println!("cargo:rustc-link-arg-bins={arg}");'
                for arg in ("--nmagic", "-Tlink.x", "-Tdefmt.x")
            )
        (out / "build.rs").write_text(
            'fn main(){consortium_builder::build_script::configure();'
            'println!("cargo:rustc-check-cfg=cfg(hil, values(\\"pair\\",\\"memory\\",\\"tty\\",\\"openamp\\",\\"debug\\"))");'
            + link
            + ("" if counter else f' println!("cargo:rustc-cfg=hil=\\"{mode}\\"");')
            + "}\n"
        )
    frdm95 = board == "imx95" and devkit in (
        profile["devkit"],
        "imx95-15x15-frdm-rpmsg",
    )
    if mode != "memory" or frdm95:
        manifest += f"\n[remoteproc.{core}]\n"
    if mode != "memory":
        manifest += f"index={index}\n"
    if frdm95:
        # mx95frdmrpmsg grants the Linux loader M7 TCM, unlike the EVK
        # where it can also load code into DDR at 0x80000000.
        for name in ("vector", "flash", "ram"):
            window = base["remoteproc"][core][name]
            manifest += (
                f"{name} = {{ origin = {window['origin']:#x}, length = {window['length']:#x}, "
                f"reserve = {str(window['reserve']).lower()} }}\n"
            )
    if mode == "debug":
        manifest += f'\n[dbg.{core}]\nbackend="rpmsg"\nlink="echo"\nmtu=255\n'
    if counter:
        example = ROOT / f"examples/rpmsg-{mode}/Consortium.toml"
        channel = example.read_text().split("[[ipc.channel]]", 1)[1]
        manifest += "\n[[ipc.channel]]" + channel.replace("cm33", core).replace(
            "ipcc1", block
        )
        path = dest / "Consortium.toml"
        path.write_text(manifest)
        return path
    for n, name in enumerate(
        ["echo", "probe"] if mode in ("pair", "debug") else ["echo"]
    ):
        channel = base["ipc"]["channel"][0]
        manifest += f"""
[[ipc.channel]]
name = "{name}"
pattern = "{"memory" if mode == "memory" else "rpmsg"}"
doorbell = "{block}"
primary = "linux"
secondary = "{core}"
mtu = {496 if mode in ("tty", "openamp") else 495}
"""
        for party, ty in [("linux", "Command"), (core, "SensorReading")]:
            flags = ""
            if mode == "memory":
                flags = f", chan={channel['party'][party]['chan']}"
            if (party == core and mode == "openamp") or (
                party == "linux" and mode == "tty"
            ):
                flags = ", foreign=true"
            manifest += f'party.{party}={{type="{ty}"{flags}}}\n'
        if mode == "memory":
            window = channel["config"]["memory"]
            manifest += (
                f"config.memory={{base={window['base']},length={window['length']}}}\n"
            )
        elif mode == "openamp":
            manifest += 'config.service="rpmsg-raw"\n'
        else:
            manifest += f"config.address={256 + n}\n"
            if mode == "tty":
                manifest += 'config.service="rpmsg-tty"\n'
    path = dest / "Consortium.toml"
    path.write_text(manifest)
    return path


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("board", choices=BOARDS)
    parser.add_argument(
        "mode",
        choices=["pair", "memory", "openamp", "tty", "debug", "c-linux", "c-firmware"],
    )
    parser.add_argument("--index", type=int, default=0)
    parser.add_argument("--devkit")
    print(prepare(**vars(parser.parse_args())))
