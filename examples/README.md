# Consortium examples

## RPMsg with C peers

Each family has `ipc-rpmsg-c-linux` (C Linux client, Rust firmware) and
`ipc-rpmsg-c-firmware` (Rust Linux client, C firmware). They share the
[counter protocol](shared/rpmsg/common/) and the [Linux](shared/rpmsg/c-linux/)
and [OpenAMP](shared/rpmsg/c-firmware/) implementations. For R1–R8, TTY and
debug logging see the [hardware runbook](../docs/book/src/dev/verification/index.md#rpmsg-board-runs).

## Utilities

- [`utils/defmt-host`](utils/defmt-host/) maps a CDBG UIO ring, drains all defmt
  messages currently available, and exits without polling.

## pocket-hmi

[`pocket-hmi`](pocket-hmi/) is a minimal PocketJS project for the `pocket` HMI
engine, built against the npm `@pocketjs/framework`. The `consortium-hmi-pocket`
headless test and `kiosk` example load its `dist/` output.

## Family projects

| Directory               | Platform behavior                         | Chips in this family                                               |
| ----------------------- | ----------------------------------------- | ------------------------------------------------------------------ |
| [stm32mp25](stm32mp25/) | STM32MP2                                  | STM32MP21, STM32MP23, STM32MP25                                    |
| [imx93](imx93/)         | i.MX 9 without a dedicated system manager | MIMX93, MIMX93W, potentially MIMX91 for Expansion and SUP-F/G only |
| [imx95](imx95/)         | i.MX 9 with a dedicated system manager    | MIMX95, MIMX952, MIMX937, MIMX94                                   |

Each manifest selects a concrete board. The groupings describe how to add
projects and do not imply support for every chip listed.

- `blink` toggles an output every 500 ms. Check pad ownership first. On the
  DK use PH6. On FRDM use an external LED with a series resistor on GPIO_IO05
  (i.MX 93) or GPIO_IO14 (i.MX 95).
- `ipc-memory` and `ipc-rpmsg` send sensor readings to Linux.
- `ipc-uart` and `ipc-can` on imx93 and stm32mp25 add a wired channel.
  The combined `ipc-wired` fixture exercises both configurations. These
  projects need matching external peers for traffic.
- `scmi` on imx95 reads the BUSAON rate from the System Manager.
- `melt-pot` combines IPC, debug, a trusted application and a web frontend.
  `rich` illustrates peripheral and memory allocation.
- `hil/<suite>` contains individual hardware tests. See the
  [wired peer instructions](../docs/book/src/dev/verification/index.md#wired-ipc-com-a3) and
  [hardware runbook](../docs/book/src/dev/verification/index.md#project-map).

Each project owns its manifest and endpoint crates. Family-specific helpers live
in `<family>/shared/`. [shared/](shared/) contains common messages, endpoint
build scripts, application code and HIL logic. Open an endpoint directory in
your editor with `csti` on PATH. Cargo runs generation through the build script
and uses the project's `target/consortium/generated/` directory.

```sh
csti check --manifest examples/imx93/ipc-memory/Consortium.toml
csti build --linux /root/linux --manifest examples/imx93/hil/bringup/Consortium.toml --dist dist-bringup
# On the board, beside the staged tree
sh scripts/hil/run.sh imx93 bringup dist-bringup
```

Use `just generate-examples` for the full manifest matrix. On macOS run
Rust commands through `just linux-full '...'`. Full builds need the matching
BSP, plus the OP-TEE and HMI dependencies for projects using those services.
