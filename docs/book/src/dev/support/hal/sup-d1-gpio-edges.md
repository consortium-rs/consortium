# SUP-D1: GPIO Edge Interrupts

**Status:** plan, 2026-12-19; facts checked the same day against RM0457 Rev 5,
STM32CubeMP2, `linux-imx` (`95410b0`, Nov 26 2026), MCUX `PERI_RGPIO.h` and `imx-sm`
(sources below). Roadmap item:
[`SUP-D1`](../../roadmap/support.md#sup-d-cross-cutting-runtime-and-complete-generated-trees).

`Input<'d, Async>` and `embedded_hal_async::digital::Wait` on both chip HALs, the
STM32MP2 EXTI PAC block and driver, the i.MX RGPIO interrupt path, and the generated
`Irqs` entries for manifest pins with `interrupt`. The user-facing shape is already
decided in [Pin Assignment](pin-assignment.md#controller-core-pins-users-build-the-driver):

```rust
let door = Input::new(p.DOOR_OPEN, Irqs);   // [gpio] PD3 = { mode = "input", interrupt = "both" }
door.wait_for_falling_edge().await;
```

This page settles how that shape is built.

## Why this is next

Every remaining `SUP-C` and `SUP-R` item is a board run (`SUP-C1.8`–`C1.10`,
`C2.9`, `C3.6`–`C3.7`, `SUP-R0`, `SUP-R5`) or waits on one (`SUP-C3.8` is needed only
before `SUP-C3.7`, which is blocked). `SUP-D1` is the first `SUP-D` item, needs no
board to build, and its own check (one edge per button press) can ride on the open
board runs. `SUP-D2` and `SUP-D5` are smaller and independent; `SUP-D4` is the large
one and is unaffected by this item.

## Where things stand

- `consortium_hal::gpio::__gpio_modes!` already defines `Input<'d, M: Mode = Blocking>`
  with only `new_blocking`.
- Both `gpio.rs` have an unwired per-port `State` (one `AtomicWaker` per pin) and a
  public `on_interrupt::<T>(mask)`, the last public `on_interrupt` in either HAL.
- i.MX: `gpio::Lines { int0, int1 }` is generated from the dumps (i.MX 93 CM33 and
  i.MX 95/952 CM7 both take `GPIOn_0`/`GPIOn_1` as direct NVIC lines). The PAC has
  `ICR.IRQC`/`IRQS`/`LK`/`ISF`, `ISFR[0..2]`, `PCNS` and `ICNS`.
- STM32MP2: `gpio::Lines {}` is empty. The register IR exists
  (`database/peri/stm32mp/exti_v1.yaml`, `exti_core_v1.yaml`, with `EXTICR`,
  `RTSR`/`FTSR`, `RPR`/`FPR` and `C1`–`C3` `IMR`), but `gen_blocks.py` does not list
  it, so there is no PAC module. The CM33 dumps carry `EXTI1`/`EXTI2` with one NVIC line
  per EXTI line (`EXTI1_0`…`EXTI1_15`, `EXTI2_0`…`EXTI2_15`); the CM0+ dump carries only
  `EXTI2` with the two grouped lines `EXTI2_L`/`EXTI2_H`.
- `consortium-cfg` already parses `interrupt` (`Edge`), validates it
  (`resolve/pins.rs`), claims `ResourceKey::ExtiLine(line)` on STM32MP2, and the RIF
  renderer emits `RIF_EXTI<n>_RESOURCE(line)` with `EXTI2` for the CM0+ and `EXTI1`
  otherwise. Generated code hands the pin out as `Assigned<'static, InputMode>` and binds
  nothing.

## Checked facts

### STM32MP2

| Fact                                                                                                                                                                                       | Source                                                                                                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------- |
| On the A35 and M33, **both** EXTI1 and EXTI2 accept every port, GPIOZ included. The CM0+ reaches only EXTI2, and only GPIOZ through it.                                                    | Cube `stm32mp2xx_hal_exti.h` (`IS_EXTI1_GPIO_PORT`, `IS_EXTI2_GPIO_PORT`); `HAL_EXTI_ConfigLineAttributes` ("EXTI1 can't be accessed from M0Plus") |
| Linux routes every MP25 port, GPIOZ included, through EXTI1.                                                                                                                               | `stm32mp251.dtsi`: `pinctrl` and `pinctrl_z` both `interrupt-parent = <&exti1>`, `st,syscfg = <&exti1 0x60 0xff>` |
| `EXTICRn` at `0x60`, four 8-bit fields; MP25/MP23 ports A–K are `0x00`–`0x0A`, Z is `0x0B`. On MP21 (no J/K) Z is `0x09`.                                                                  | RM0457 §34.7.22; Cube `EXTI_GPIOx`                                                                        |
| CPU1 = A35 (`C1IMR` at `0x80`), CPU2 = M33 (`C2IMR` at `0xC0`), CPU3 = M0+ (`C3IMR` at `0x100`, EXTI2 only).                                                                                | RM0457 (CID table); Cube `getExtiConnector`; chip dumps `EXTIn_Cm`                                         |
| Linux writes only its own `C1IMR` (zeroed at probe) and read-modify-writes `RTSR`/`FTSR`. Its optional hwspinlock is not wired in any MP2 device tree.                                      | `irq-stm32mp-exti.c` (`stm32mp_exti_chip_init`, `stm32mp_exti_set_type`); no `hwlocks` in `stm32mp2*.dtsi` |
| With CID filtering enabled for a line (`EXTI_EnCIDCFGR`), another CID's writes to that line's bits in `RTSR`, `FTSR`, `RPR`, `FPR`, `CmIMR` and its `EXTICR` field are discarded and its reads return 0. | RM0457 §34.6.3 and Table 243 ("bit wise access filtering", "bit field wise")                              |
| An edge that arrives while `RTSR`/`FTSR` is being written does not set the pending bit.                                                                                                    | RM0457, `RTSR1` note                                                                                      |

So the CM33 uses **EXTI1 for every port**, as Linux does, and RIF makes the shared
registers safe to read-modify-write, **provided the line's RIF entry is applied**. Without
the staged RIF snippet, the CM33 and Linux race on `RTSR`/`FTSR` with no lock.

The earlier draft of this page called the core-based controller choice a defect for
GPIOZ; it is not (the CM33 reaches GPIOZ through EXTI1). What remains wrong is narrower:
`ExtiLine(u8)` has no controller, so a CM0+ pin (EXTI2 line _n_) and a CM33 or AP pin
(EXTI1 line _n_) are rejected as a conflict though they use different controllers.

### i.MX 9

| Fact                                                                                                                                                                  | Source                                                                                      |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| Linux requests only the port's first interrupt and never sets `IRQS`, so its pins raise `GPIOn_0` and flag `ISFR[0]`.                                                 | `gpio-vf610.c`: `platform_get_irq(pdev, 0)`; `irq_unmask` writes `irqc << 16` only         |
| **At probe, Linux writes 0 to every pin's `ICR` on the port and `~0` to `ISFR[0]`.** That clears `IRQC` and `IRQS` on controller-owned pins too.                     | `gpio-vf610.c` probe: "Mask all GPIO interrupts", "Clear the interrupt status register"   |
| On i.MX 95 the System Manager can boot the M7 before the AP (`boot=2` against `boot=3` in `mx95frdmrpmsg.cfg`), so M7 firmware can arm a pin before Linux probes its port. | `imx-sm` `configs/other/mx95frdmrpmsg.cfg`; `sm/doc/config.md` (`boot`)                     |
| `ICR` has `IRQC[19:16]`, `IRQS[20]`, `LK[23]`, `ISF[24]`; `IRQC` 9/10/11 are rising/falling/either edge with interrupt.                                                | MCUX `PERI_RGPIO.h` (i.MX 93), matching Linux's `PORT_INT_*`                                |
| `ICNS.NSE0`/`NSE1` select secure or non-secure access per interrupt output, beside `PCNS` per pin. The System Manager does not program either.                        | MCUX `PERI_RGPIO.h`; no `PCNS`/`ICNS` access in `imx-sm` sources                            |
| The M7 logical machine runs non-secure (`DFMT0: sa=nonsecure`).                                                                                                        | `mx95frdmrpmsg.cfg`, `LM1`                                                                  |

Not confirmed from source, and so checked on the board (D1.8): that `ISFR[1]` flags
exactly the pins with `IRQS = 1`; which fields `ICR.LK` freezes; and the reset value
of `ICNS` on i.MX 95. The i.MX reference manuals are behind an NXP login, so these
are board checks rather than reading.

## Design

### The pattern: the handler masks and records, the future reads the record

1. The future, on first poll, registers its waker, clears any stale pending flag for
   its pin, selects the edge, and unmasks the pin, in that order.
2. The handler reads its pending pins, restricted to the pins this core armed, masks
   them, clears their flags, **sets a per-pin fired bit in `State`**, then wakes.
   It never re-arms.
3. The future is ready when its fired bit is set, and it consumes the bit. It does
   **not** treat "masked again" as "fired", as Embassy does, because on i.MX Linux's
   probe can mask the pin without any edge; that must leave the wait pending, not
   complete it falsely.
4. `Drop` masks the pin and clears its fired bit, so a cancelled wait leaves nothing
   armed. This mirrors the bell `LineWait` rule: disarm on drop, never acknowledge.

`wait_for_high`/`wait_for_low` check the level after arming and return at once if it is
already there; the edge waits (`rising`, `falling`, `any`) arm only. Level-sensitive
hardware modes are not used: RGPIO's logic-level `IRQC` re-fires until the pad changes,
and EXTI has none for GPIO.

### Shared HAL (`consortium-hal`)

- A new mode marker `gpio::InterruptMode<P>`, next to `InputMode`. The manifest's
  `mode = "input"` with `interrupt` assigns `Assigned<'d, InterruptMode<P>>`; without
  `interrupt` it stays `InputMode`. That is what makes "`Input::new` only for a pin with
  `interrupt`" a type error, as the pin-assignment design requires.
- `P` is the pad singleton type, and `P: EdgePin` names `type Interrupt` and
  `type Handler`, so `Input::new(pin, _irq: impl Binding<P::Interrupt, P::Handler>)`
  checks the binding at compile time. Generated code writes
  `Assigned<'static, InterruptMode<peripherals::PD3>>`; neither it nor the user names
  EXTI, as decided. `Input<'d, Async>` drops `P` after construction, so user
  signatures stay `Input<'_, Async>`.
- `__gpio_modes!` gains an `@async` arm: `Input<'d, Async>` with `is_high`/`is_active`,
  `InputPin`, the `wait_for_*` inherent methods, `wait_for_active`/`wait_for_inactive`
  (polarity-aware, the Consortium API), `wait()` for the manifest's edge, and
  `embedded_hal_async::digital::Wait`. The chip HAL supplies arm/disarm/fired on
  `RawPin`.
- `embedded-hal-async` becomes a dependency of both chip HALs if it is not one already
  (Apache-2.0/MIT, `no_std`).

### STM32MP2: EXTI

**PAC (D1.1).** Add `("consortium-pac-stm32mp2", "exti")` and `"exti_core"` to
`gen_blocks.py`'s `BLOCKS`. MP21's EXTI layout is checked against MP25's by the existing
per-die comparison in `parse_stm32.py`; if it differs, it gets `exti_stm32mp21.yaml`
and is mounted like `rcc`/`i3c`.

**Data (D1.2).** A table in `gen_peripherals.py`, beside the IRQ and DMA tables and
citing the sources above: per die, each bank's `EXTICR` value (MP25/MP23 A–K, Z = `0x0B`;
MP21 A–I, Z = `0x09`); per core, its controller (CM33 → EXTI1, CM0+ → EXTI2) and `IMR`
bank (`C2`, `C3`). The generator emits the EXTI line type per pad
(`impl_gpio_pin!(PD3, GPIOD, 3, EXTI1_3)`) where the core has a typed line, and
`just pac-test` checks every row. `gpio::Lines` stays empty: the line belongs to the
pad, not the port.

**Driver (D1.3).** A private `exti` module; no public type names EXTI.

- `Input::new` writes the pin's `EXTICR` field once. Arm: clear the `RPR`/`FPR` bit, set
  `RTSR`/`FTSR` per requested edge, set this core's `C2IMR` bit. Disarm: clear the `IMR`
  bit. Read-modify-writes run in a critical section, which covers this core; RIF CID
  filtering covers the others (see the facts above).
- `gpio::InterruptHandler<I>` per `EXTI1_n` line type: read `RPR | FPR` for line _n_,
  clear the `IMR` bit, W1C both flags, set the fired bit, wake. One waker and fired bit
  per EXTI line, since the resolver allows one pin per line and controller.
- The CM0+ has only `EXTI2_L`/`EXTI2_H` and no PAC interrupt table: it gets the driver
  but no typed binding, a `#[doc(hidden)]` `exti::on_grouped_interrupt(range)` for its
  hand-written vectors, and no `EdgePin` impl, so `Input::new` does not compile there.
  Generated code rejects `interrupt` on a CM0+ pin with a diagnostic.
- **Runtime RIF check.** If the core can read the line's `EnCIDCFGR` (it is "secure and
  privileged trusted domain CID" only, so probably not from the non-secure M33),
  `Input::new` refuses a line that is not filtered to its CID, as the drivers' RIFSC
  check does. Otherwise the requirement is documented, and `csti`'s RIF report already
  lists the entry the user must apply.

### i.MX 9: RGPIO

**Which output.** Controller-owned pins set `IRQS = 1`, and the controller core binds
**`GPIOn_1` only**. Linux owns `GPIOn_0` and `ISFR[0]`, so a port shared with Linux never
asserts a line on the core that does not own the pin.

**Linux's probe.** Because `gpio-vf610` zeroes every `ICR` on the port at probe, a pin
the controller armed before that probe silently stops interrupting. With the fired-bit
readiness above, that is a hang, not a false edge. Three ways out, one to decide
(decision 3 below):

- **(a) Lock.** Write `ICR` with `LK = 1`, so Linux's write is discarded. The edge is
  then fixed until reset, the manifest's `interrupt` becomes the hardware edge, and
  masking moves to the NVIC line, which is the controller's alone since Linux uses
  `GPIOn_0`. Needs the board to confirm that `LK` freezes `IRQC`/`IRQS` (on Kinetis
  `PORT_PCR`, `LK` froze only bits 15:0).
- **(b) Order.** Require Linux to probe the port before the controller arms: true for
  remoteproc-started firmware, false for an i.MX 95 M7 the System Manager boots first.
  `consortium-cfg` would warn for a boot-container M7 with interrupt pins on a port the
  AP also uses.
- **(c) Exclusion.** A port with a controller interrupt pin is disabled in the
  generated `consortium.dtsi`, so Linux never probes it; AP pins on that port become a
  diagnostic.

**Driver (D1.5).**

- Arm: W1C the pin's `ISFR[1]` bit, then write `ICR[n] = IRQC(edge) | IRQS(1)`. Disarm:
  `ICR[n] = IRQS(1)` (`IRQC = 0`), or the NVIC mask under option (a). `ICR` is per pin,
  so no write crosses pins.
- `gpio::InterruptHandler<GPIOn>` on `GPIOn_1`: `ISFR[1]` masked by this port's armed
  set (kept in `State`; the read must not trust `IRQS` alone), disarm each, W1C, set the
  fired bit, wake.
- **Security.** On i.MX 93 the CM33 hands over non-secure, so D1.6 adds `ICNS.NSE1` for
  each port with a controller interrupt pin to the generated secure stage, beside the
  `PCNS` write `emit/platform/imx93.rs` already makes (`ICNS` is at `+0x14`, through the
  secure alias, before the port is granted). On i.MX 95/952 the System Manager programs
  neither register and the M7 is non-secure, so whether the M7 can reach `ICR`/`ISFR[1]`
  depends on the reset value or on TF-A; the board run checks it before any code is
  written for it.

### `consortium-cfg`

- **D1.4, resolver:** `ResourceKey::ExtiLine { controller: u8, line: u8 }`, with the
  controller from the core (D1.2's table, moved into `consortium-data`); the RIF renderer
  reads it from the key. Diag tests: `PA3` (CM33) + `PC3` (AP key) still conflict;
  `PZ3` (CM0+) + `PA3` (CM33) no longer do. `interrupt` on a CM0+ pin becomes a
  diagnostic (next free `CFG` code in the GPIO range).
- **D1.7, emission:** a pin with `interrupt` is assigned as
  `Assigned<'static, gpio::InterruptMode<peripherals::<PAD>>>` (`assignment.rs`), and
  `Peripherals::bindings` adds one `Irqs` entry per distinct line among this core's
  interrupt pins (`EXTI1_3 => …`, `GPIO2_1 => …`, deduplicated when two pins share an
  RGPIO port), with the NVIC priority set once per vector as for the other drivers.
  Plus whatever decision 3 adds (a warning, or the port's `status = "disabled"`).
- Snapshots under `crates/consortium-cfg/tests/` for an MP25 CM33, an i.MX 93 CM33 and
  an i.MX 95 M7 manifest with one interrupt pin each, and the UI test that a
  `mode = "input"` pin without `interrupt` does not build `Input::new`.

## Steps

| ID         | Step                                                                                    | Tests                                                                                                   |
| ---------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `SUP-D1.1` | EXTI PAC blocks (`exti`, `exti_core`); MP21 layout comparison                           | `just pac-verify`, `just pac-test`                                                                      |
| `SUP-D1.2` | Port values, core controller and `IMR` bank as data; pad → line types                   | `pac-test` row checks; `just test hal host` for every chip feature                                      |
| `SUP-D1.3` | Shared `InterruptMode<P>`, `Input<'d, Async>`, `Wait`; MP2 EXTI driver and handler      | Fake-register tests of arm/handler/drop order; trybuild: `Input::new` on `InputMode`, wrong binding     |
| `SUP-D1.4` | `ExtiLine { controller, line }`; RIF entry from the key; CM0+ diagnostic                | Diag UI tests; RIF snippet snapshot                                                                     |
| `SUP-D1.5` | RGPIO arm/disarm, `GPIOn_1` handler, armed-set masking, decision 3                      | Fake-register tests, including a foreign `IRQS = 0` flag left alone and an `ICR` zeroed under a waiter |
| `SUP-D1.6` | i.MX 93 `ICNS.NSE1` grant; i.MX 95 only if the board shows it is needed                 | Secure-stage grant snapshot                                                                             |
| `SUP-D1.7` | Generated assignment type and `Irqs` entries; remove both public `on_interrupt`         | cfg snapshots; `csti check` on the melt-pot manifests                                                   |
| `SUP-D1.8` | Board runs: one edge per press, no re-entry, cancel-safe wait, and the i.MX checks above | DK, FRDM-i.MX93, FRDM-i.MX95, on the `SUP-C` runs                                                       |

The fake-register tests follow the bell tests' shape (`bell/tests.rs`): drive the
handler and the future by hand against a heap-backed register block, and check each
ordering claim (a flag set before arming is cleared and not reported; a flag set between
arm and park wakes; a drop masks; a spurious wake stays `Pending`; a disarm by a third
party leaves the wait pending).

Docs as the steps land: `AGENTS.md` (GPIO no longer keeps a public `on_interrupt`; the
`Irqs` paragraph), the gap analysis entry, `pin-assignment.md` item 12, and the support
changelog.

## Decisions

1. **What the manifest edge means.** Proposed: `interrupt` claims and binds the line;
   each wait picks its edge, as `Wait` requires, and `Input::wait()` waits for the
   manifest's edge. If decision 3 picks the lock, i.MX pins instead have the manifest
   edge fixed in hardware: `"both"` still serves every `Wait` method (the level after the
   edge tells which), while `"rising"`/`"falling"` pins serve only their own edge and the
   level waits, and the others return an error.
2. **`IRQS = 1` for controller pins on i.MX:** settled by `gpio-vf610`'s source.
3. **Linux's probe on shared i.MX ports:** lock, order or exclusion (see the RGPIO
   section). Recommended: try (a) on the D1.8 board run first, since it keeps shared
   ports working whatever the boot order; fall back to (c) if `LK` does not freeze
   `IRQC`.
4. **Cross-core read-modify-write on EXTI:** settled by RM0457 §34.6.3, given the line's
   RIF entry is applied.

## Out of scope

- Wake from low power through EXTI or RGPIO (`SUP-D3`).
- Typed bindings for the CM0+ (no PAC interrupt table).
- Debounce: a user concern on controller cores, and `use.key`'s on the AP.
- DMA requests from GPIO edges (RGPIO's DMA `IRQC` values).

## Estimate

5–7 focused days: about a day each for D1.1–D1.2 and D1.4, two for D1.3 and D1.5
together (the shared async arm is written once), a day for D1.6–D1.7. Board runs are
on top and ride on the `SUP-C` runs; decision 3 may add a day once the board answers
the `LK` question.
