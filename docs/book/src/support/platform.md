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
