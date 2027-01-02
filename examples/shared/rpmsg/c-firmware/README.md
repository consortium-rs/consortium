# Rust Linux client and C controller

The [Rust client](app.rs) discovers the controller by remoteproc
index, service and destination. The [OpenAMP callback](counter_service.h)
validates each [counter request](../common/) and replies to its source.

See the [hardware runbook](../../../../docs/book/src/dev/verification/index.md#rpmsg-board-runs) for build, staging and board checks.

The [common rules](openamp.mk) build OpenAMP and libmetal from CubeMP2.
The [DK port](stm32mp25/main.c) uses the non-secure M33 platform files
from the OpenAMP TTY project and adapts the linker script under `build/`.
Append `ECHO=1` to the Make command for the R5 peer. It returns every payload
unchanged from the same endpoint, in place of the counter used by R8.

The [bare-metal loop](imx9/main.c) polls MU1_A or MU7_B, drains RR1 and
services both virtqueues. It uses TR1 for notifications. Polling keeps this
small example busy while idle. It assumes Linux boots a fresh controller
through remoteproc. Restart firmware to renegotiate the transport.

| Board      | Vector address                               | Linux resource table | Vring pair                 | Buffer pool  |
| ---------- | -------------------------------------------- | -------------------- | -------------------------- | ------------ |
| FRDM-IMX93 | `0x0ffe0000` secure, `0x0ffe2000` non-secure | `0x2001e000`         | `0xa4000000`, `0xa4008000` | `0xa4020000` |
| FRDM-IMX95 | `0x00000000`                                 | `0x88220000`         | `0x88000000`, `0x88008000` | `0x88020000` |

On i.MX 93, [secure startup](imx9/secure.c) opens the MU clock and waits
for Linux to set DRIVER_OK. It copies status, negotiated features and the
two ring addresses to the non-secure image before handoff. The live table
stays in secure TCM block 30. Startup also closes the secure stack and the
M33's EdgeLock Enclave mailbox to Linux until the SoC resets, and leaves a
fault record at `0x20001000` (`0x20201000` for Linux). On i.MX 95 the M7 reads the live table in DDR.
Both ports check the ring addresses and map the shared regions as non-cacheable.

[The smoke test](imx9/smoke.py) executes the Arm images with Unicorn.
It checks the boot vectors and resource table, supplies Linux-style rings,
checks the name service announcement and sends a bad version followed by
the three counter requests. The test models MU registers and starts the
non-secure M33 vector explicitly at the TrustZone transition. Only the
hardware run can verify real access grants, cache behavior and mailbox timing.
