# Platform management

A peripheral needs an owner, a valid route to its pads, a running clock and
permission to use the hardware. The manifest describes the requested setup.
The board's running firmware determines which permissions are available.

| Platform    | What happens when firmware opens a driver                                                                                             |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| STM32MP2    | The HAL checks resource isolation and enables the RCC gate. Board security settings determine the core's access.                      |
| i.MX 93     | Non-secure M33 code requests clock and pad access from a secure stage through CMSE. All-secure firmware can use the register backend. |
| i.MX 95/952 | The M7 uses an SCMI mailbox to request services from the System Manager. A clock can be readable without permission to change it.     |

[Granting resources on the board](grants.md) explains how to apply and verify those permissions.

## Clock lifetime and rate

A driver holds a clock claim while it owns the hardware. Splitting a driver
keeps the claim alive until both halves release it. Several instances can
share a clock gate, so dropping one driver need not turn the clock off.

Enabling a gate does not select a parent or program a new frequency.
`frequency = 100_000` on an I²C bus requests a wire rate. A
`[clock.<node>]` expectation describes the clock feeding the hardware.
Rates and tolerances use integer hertz. On i.MX 95/952 generated startup
reads the clock rates into a snapshot. A later external rate change does
not refresh that snapshot.

## Reading failures

A denied claim can surface as `NotGranted` during construction. A missing
backend and a denied permission have different causes. A valid manifest
cannot make a direct access to a protected register safe. On the
STM32MP257F-DK OpenSTLinux configuration, reading the UID through BSEC
from the M33 triggered a board reset.

[Clock expectations](../content/guide/manifest.md#clock-expectations-and-board-inputs)
describe validation. [Deployment](../content/guide/build-and-deploy.md#staging-tree)
describes the platform files used by the board integrator.

## i.MX 9 chip identity

Use `consortium_hal_imx9::uid::Reader` with the RT mailbox on i.MX 93 or
ELE MU5 on i.MX 95/952. Its unsafe constructor requires exclusive mailbox
access and a 64-byte-aligned, uncached 256-byte reservation accessible to
ELE. Supply both the CPU pointer and the system address. Keep the buffer
reserved even if a request times out.

`read` polls with a finite budget. `read_interrupt` requires a typed binding
to `uid::InterruptHandler` and waits synchronously for the RX interrupt.
Each call submits a fresh request. After success `uid::uid()` reads the
cached ID. `Uid::serial()` returns 32 uppercase hex digits in ELE word order.
See the [hardware runbook](../dev/verification/index.md#ele-uid-sup-d21)
for current board limits.
