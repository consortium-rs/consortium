# Platform Management Subsystem

> **Archived.** This document records an earlier design or plan. See the [platform management internals](../../support/pmi/index.md) for current behavior.

Platform management (PMI) is how a core obtains resources it does not own: clocks,
pins, power domains, and resets. It is the subsystem behind `consortium-hal`'s `pmi` and
`claim` modules and their backends: `consortium-pmi-scmi` and `consortium-pmi-cmse`.
The provider traits were the `consortium-pmi` crate until 2026-12-10. (PMI is not HMI: one is the
platform's control plane, the other the user interface.)

## Why it exists

Who owns a resource differs per chip, and so does how a core gets it:

| Chip              | Owner of clocks / pins / power / reset      | How a controller core gets one |
| ----------------- | ------------------------------------------- | ------------------------------ |
| STM32MP2, i.MX 93 | Nobody in particular (Linux, by convention) | Writes RCC/CCM/IOMUXC directly |
| i.MX 95, i.MX 952 | The System Manager on the CM33              | Asks it over SCMI              |
| RISC-V platforms  | A platform microcontroller                  | Asks it over RPMI              |

Before PMI, the i.MX 95 path did not exist: `consortium-hal-imx9`'s `clock` module is
deliberately inert there, and [pin assignment](../pin-assignment.md) item 4 had no
way to mux a pad from the M7. Drivers and generated `init()` should not have to know
which row they are on.

## Layering

```text
HAL drivers, generated init()
        │  ClockProvider / PinctrlProvider / PowerProvider / ResetProvider
        ▼
consortium-hal::pmi       provider traits, opaque u32 ids, async (RPITIT + MaybeSend)
        │
        ├── consortium-pmi-scmi   SCMI agent: header, status, SMT, BASE/CLOCK/PINCTRL/POWER/RESET
        ├── consortium-pmi-cmse   Armv8-M secure stage and services (i.MX 93)
        └── (consortium-pmi-rpmi) RISC-V — future
        │
        ▼
consortium-core           Region (the SMT window) + Doorbell (MU, IPCC, …)
```

This mirrors IPC — `consortium_core::ipc` traits over `consortium-ipc-transport-*` — and,
like IPC, it sits on `consortium-core`'s primitives rather than on IPC itself. An SCMI
channel is a shared window plus a doorbell, exactly what a CIPC link is made of, but its
contract is a fixed request/response protocol with vendor firmware, not typed messages
between two endpoints the user writes. That is why the bells were moved out of the
shared-memory IPC transport into `consortium-core` first.

## Design decisions

- **Async provider traits.** Every operation returns `impl Future + MaybeSend`. A
  message backend waits on the platform; a register backend completes on first poll.
  Methods take `&mut self`, so one handle carries one request at a time — for SCMI,
  one outstanding command per channel, with no token table.
- **Opaque identifiers.** `ClockId`, `PinId`, … are `u32` newtypes numbered by the
  backend. SCMI passes them through as domain ids; mapping a manifest name to a number
  is `consortium-cfg`'s job, not the trait's.
- **Completion is a choice.** `Completion::Doorbell(line)` parks on a line the platform
  rings and sets the SMT completion-interrupt flag; `Completion::Poll` spins on the
  free bit, yielding between polls.
- **The exchange is core's non-waiting pair.** `SmtTransport` implements
  `consortium-core`'s `TrySendTransport`/`TryRecvTransport` (a busy channel, or a reply
  not yet written, is `WouldBlock`), and its async and blocking waits are core's
  `park_until` and `spin_until` over the same attempt — the same pieces the IPC
  shared-memory transport uses. `Client::blocking_call` is what a synchronous `init()`
  would drive; it takes a deadline because a blocking call cannot be wrapped in an
  outer timeout.
- **Version-dependent layouts are queried, not assumed.** `CLOCK_CONFIG_SET` gained an
  OEM word in clock protocol 3.0; the client asks the clock version once and caches it,
  as Linux does.
- **The spec, as Linux implements it, is the reference.** Message ids, payload layouts,
  SMT offsets, and status codes were checked against `drivers/firmware/arm_scmi`.

## What is not built

1. **The i.MX 95 binding.** Which MU, which lines, and which SMT window the System
   Manager gives the M7 come from the SM configuration (`imx-sm/configs/mx95evk.cfg`),
   not from the reference manual. That belongs in the chip database as an SCMI record
   (transport bell, a2p/p2a lines, shmem window, agent), with `Session` reserving the MU
   so no `[[ipc.channel]]` can claim it. Built in
   [i.MX 95 System Manager Binding](../sup-b2-imx95-binding.md) (SUP-B2, 2026-12-07), with BASE
   passed on an FRDM-i.MX95. The agent is still built by hand; generated `init()`
   constructs it in SUP-C.
2. **Lowering.** `consortium-cfg` should turn `[peripheral.*] clock`/`frequency` and
   `pin.*` into provider calls for SM chips. Generated MCU `init()` is synchronous and
   infallible today, so this needs either an async bring-up step or a polled one.
3. **More of SCMI.** The platform (server) role, delayed responses and notifications,
   PERF/SENSOR/VOLTAGE/SYSTEM, and NXP's vendor protocols (LMM, BBM, misc).
4. **A register backend**, implementing the same traits from today's direct-access
   paths, after which `consortium-hal`'s unused `ClockControl` can go.
5. **RPMI** for RISC-V platforms.

## Access control

PMI also owns granting a core what it does not own, the scope of the April
[RPI design](../rpi.md). An ownership decision is made once, in the
[access-control IR](../pin-assignment.md#access-control-ir), and rendered per
family. On i.MX 93 the renderer is `consortium-pmi-cmse`: a generated secure stage that grants
the CM33's user code what it needs at reset and hands over in non-secure state, and
CMSE services that back the HAL's claim seam (`consortium-hal::claim`) for each
peripheral's clock and pads;
see [Secure Stage and CMSE](../secure-stage.md).
