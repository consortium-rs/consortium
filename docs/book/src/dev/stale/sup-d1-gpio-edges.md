# SUP-D1: GPIO Edge Interrupts

> **Archived.** Completed implementation plan. See [current guidance](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/support/assistance.md#driver-review).

**Status:** Done (2026-12-22).
Facts checked the same day against RM0457 Rev 5, STM32CubeMP2, `linux-imx` `lf-6.18.y`
(`95410b0`, Nov 26 2026, the supported kernel), MCUX `PERI_RGPIO.h` and `imx-sm`
(sources below). The decisions are recorded in the
[roadmap](../roadmap/archive/2026/index.md#decisions), to revisit after the first implementation. Roadmap item:
[`SUP-D1`](../roadmap/archive/2026/support.md#sup-d-cross-cutting-runtime-and-complete-generated-trees).

`Input<'d, Async>` and `embedded_hal_async::digital::Wait` on both chip HALs, the
STM32MP2 EXTI PAC block and driver, the i.MX RGPIO interrupt path, and the generated
`Irqs` entries for manifest pins with `interrupt`. The user-facing shape is already
decided in [Pin Assignment](pin-assignment.md#controller-core-pins-users-build-the-driver):

```rust
let mut door = Input::new(p.DOOR_OPEN, Irqs);   // [gpio] PD3 = { interrupt = "both", name = "door_open", owner = "cm33" }
door.wait_for_falling_edge().await?;
```

This page settles how that shape is built.

## Why this is next

Every remaining `SUP-C` and `SUP-R` item is a board run (`SUP-C1.8`–`C1.10`,
`C2.9`, `C3.6`–`C3.7`, `SUP-R0`, `SUP-R5`) or waits on one (`SUP-C3.8` is needed only
before `SUP-C3.7`, which is blocked). `SUP-D1` is the first `SUP-D` item, needs no
board to build, and its own check (one edge per button press) can ride on the open
board runs. `SUP-D2` and `SUP-D5` are smaller and independent; `SUP-D4` is the large
one and is unaffected by this item.

## Where things stood

Before this item, `Input<'d, M>` had only `new_blocking`; both `gpio.rs` kept an unwired
per-port `State` and the last public `on_interrupt` in either HAL; the STM32MP2 EXTI
register IR existed but had no PAC module; and `consortium-cfg` claimed
`ResourceKey::ExtiLine(line)` without a controller and bound nothing. The i.MX PAC also
lacked `ICR`: `parse_nxp.py` sized the byte-stride `PDR` array as if each element took
four bytes, so it overlapped `ICR` at `0x80` and pruned it.

## Checked facts

### STM32MP2

| Fact                                                                                                                                                                                                     | Source                                                                                                                                             |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| On the A35 and M33, **both** EXTI1 and EXTI2 accept every port, GPIOZ included. The CM0+ reaches only EXTI2, and only GPIOZ through it.                                                                  | Cube `stm32mp2xx_hal_exti.h` (`IS_EXTI1_GPIO_PORT`, `IS_EXTI2_GPIO_PORT`); `HAL_EXTI_ConfigLineAttributes` ("EXTI1 can't be accessed from M0Plus") |
| Linux routes every MP25 port, GPIOZ included, through EXTI1.                                                                                                                                             | `stm32mp251.dtsi`: `pinctrl` and `pinctrl_z` both `interrupt-parent = <&exti1>`, `st,syscfg = <&exti1 0x60 0xff>`                                  |
| `EXTICRn` at `0x60`, four 8-bit fields; MP25/MP23 ports A–K are `0x00`–`0x0A`, Z is `0x0B`. On MP21 (no J/K) Z is `0x09`.                                                                                | RM0457 §34.7.22; Cube `EXTI_GPIOx`                                                                                                                 |
| CPU1 = A35 (`C1IMR` at `0x80`), CPU2 = M33 (`C2IMR` at `0xC0`), CPU3 = M0+ (`C3IMR` at `0x100`, EXTI2 only).                                                                                             | RM0457 (CID table); Cube `getExtiConnector`; chip dumps `EXTIn_Cm`                                                                                 |
| Linux writes only its own `C1IMR` (zeroed at probe) and read-modify-writes `RTSR`/`FTSR`. Its optional hwspinlock is not wired in any MP2 device tree.                                                   | `irq-stm32mp-exti.c` (`stm32mp_exti_chip_init`, `stm32mp_exti_set_type`); no `hwlocks` in `stm32mp2*.dtsi`                                         |
| With CID filtering enabled for a line (`EXTI_EnCIDCFGR`), another CID's writes to that line's bits in `RTSR`, `FTSR`, `RPR`, `FPR`, `CmIMR` and its `EXTICR` field are discarded and its reads return 0. | RM0457 §34.6.3 and Table 243 ("bit wise access filtering", "bit field wise")                                                                       |
| An edge that arrives while `RTSR`/`FTSR` is being written does not set the pending bit.                                                                                                                  | RM0457, `RTSR1` note                                                                                                                               |

So the CM33 uses **EXTI1 for every port**, as Linux does, and RIF makes the shared
registers safe to read-modify-write, **provided the line's RIF entry is applied**. Without
the staged RIF snippet, the CM33 and Linux race on `RTSR`/`FTSR` with no lock.

The earlier draft of this page called the core-based controller choice a defect for
GPIOZ; it is not (the CM33 reaches GPIOZ through EXTI1). What remains wrong is narrower:
`ExtiLine(u8)` has no controller, so a CM0+ pin (EXTI2 line _n_) and a CM33 or AP pin
(EXTI1 line _n_) are rejected as a conflict though they use different controllers.

### i.MX 9

| Fact                                                                                                                                                                       | Source                                                                                  |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| Linux requests only the port's first interrupt and never sets `IRQS`, so its pins raise `GPIOn_0` and flag `ISFR[0]`.                                                      | `gpio-vf610.c`: `platform_get_irq(pdev, 0)`; `irq_unmask` writes `irqc << 16` only      |
| **At probe, Linux writes 0 to every pin's `ICR` on the port and `~0` to `ISFR[0]`.** That clears `IRQC` and `IRQS` on controller-owned pins too.                           | `gpio-vf610.c` probe: "Mask all GPIO interrupts", "Clear the interrupt status register" |
| On i.MX 95 the System Manager can boot the M7 before the AP (`boot=2` against `boot=3` in `mx95frdmrpmsg.cfg`), so M7 firmware can arm a pin before Linux probes its port. | `imx-sm` `configs/other/mx95frdmrpmsg.cfg`; `sm/doc/config.md` (`boot`)                 |
| `ICR` has `IRQC[19:16]`, `IRQS[20]`, `LK[23]`, `ISF[24]`; `IRQC` 9/10/11 are rising/falling/either edge with interrupt.                                                    | MCUX `PERI_RGPIO.h` (i.MX 93), matching Linux's `PORT_INT_*`                            |
| `ICNS.NSE0`/`NSE1` select secure or non-secure access per interrupt output, beside `PCNS` per pin. The System Manager does not program either.                             | MCUX `PERI_RGPIO.h`; no `PCNS`/`ICNS` access in `imx-sm` sources                        |
| The M7 logical machine runs non-secure (`DFMT0: sa=nonsecure`).                                                                                                            | `mx95frdmrpmsg.cfg`, `LM1`                                                              |

Not confirmed from source, and so checked on the board (D1.8): that `ISFR[1]` flags
exactly the pins with `IRQS = 1`; which fields `ICR.LK` freezes; and the reset value
of `ICNS` on i.MX 95. The i.MX reference manuals are behind an NXP login, so these
are board checks rather than reading.

## Design

### The pattern: the edge is fixed, the handler records, the wait reads the record

1. `Input::new` programs the manifest's edge once and enables the line through
   `<hal>::interrupt::enable_line(P::LINE)`. Nothing is masked or unmasked per wait.
2. The handler clears the flags it serves and calls `EdgeSlot::record()` for each pin,
   which marks the slot fired and wakes it **only if a wait is armed**.
3. A wait arms its slot (`EdgeSlot::arm`, which forgets earlier edges), and is ready
   when the slot has fired; it consumes the mark. It never reads a mask bit, so Linux's
   probe zeroing an i.MX `ICR` cannot complete it falsely.
4. Dropping the armed guard disarms the slot and forgets a pending mark, so a cancelled
   wait leaves nothing behind. `Drop` of the `Input` disables the edge.

Level waits arm first, then sample, so an edge between the two is kept. On `"both"`
the level after an edge tells which edge it was; a pulse shorter than the handler's
latency reads as the edge that ended it. Level-sensitive hardware modes are not used.

### Shared HAL (`consortium-hal`)

- `gpio::InterruptMode<P>` beside `InputMode`. A pin with `interrupt` is assigned as
  `Assigned<'d, InterruptMode<P>>` (`gpio::assign_interrupt`), so `Input::new` on any
  other pin is a type error. `PinHw` carries the edge (`edge: Option<Edge>`).
- `P: EdgePin` names `type Interrupt`, `type Handler` and `const LINE`, so
  `Input::new(pin, _irq: impl Binding<P::Interrupt, P::Handler>)` checks the binding at
  compile time. `Input<'d, Async>` drops `P`; user signatures stay `Input<'_, Async>`.
- `EdgeSlot` (waker, armed, fired) and its `Armed` guard; `Edge`; `Error::EdgeNotEnabled`.
- `Input<'d, Async>`: `wait()` for the manifest edge, `wait_for_{rising,falling,any}_edge`,
  `wait_for_{high,low}`, polarity-aware `wait_for_{active,inactive}`, and
  `embedded_hal_async::digital::Wait`. The chip supplies `enable_edge`,
  `disable_edge` and `edge_slot` on `RawPin`.

### STM32MP2: EXTI

**PAC (D1.1).** Add `("consortium-pac-stm32mp2", "exti")` and `"exti_core"` to
`gen_blocks.py`'s `BLOCKS`. MP21's EXTI layout is checked against MP25's by the existing
per-die comparison in `parse_stm32.py`; if it differs, it gets `exti_stm32mp21.yaml`
and is mounted like `rcc`/`i3c`.

**Data (D1.2).** `EXTI_PORTS` (per die: MP25/MP23 `ABCDEFGHIJKZ`, MP21 `ABCDEFGHIZ`,
so Z is `0x0B` or `0x09`) and `EXTI_CONTROLLER` (CM33 → EXTI1) in `gen_peripherals.py`.
Each pad is generated as `impl_gpio_pin!(PD3, GPIOD, 3, EXTI1_3, 0x03)`, and the map
gains `const EXTI`, the controller's base. The generator fails if the line is not in
the core's dump. `gpio::Lines` stays empty: the line belongs to the pad.

**Driver (D1.3).** A private `exti` module; no public type names EXTI.

- `enable`: in one critical section, the pin's `EXTICR` field, its `RTSR1`/`FTSR1`
  bits per edge, a W1C of `RPR1`/`FPR1`, then its `C2IMR1` bit. `disable` clears the
  `C2IMR1`, `RTSR1` and `FTSR1` bits. Every access touches only this pin's bit or field;
  RIF CID filtering covers the other processors.
- `gpio::InterruptHandler<PAD>` on `EXTI1_n`: if `RPR1 | FPR1` has line _n_, W1C both
  and record. One slot per EXTI line, since the resolver gives a line one pin.
- The CM0+ has no typed binding (no PAC interrupt table) and no `EdgePin` impl;
  `consortium-cfg` refuses `interrupt` on its pins.
- Not done: a runtime RIF check of the line's `EnCIDCFGR`, which the non-secure M33
  probably cannot read. The requirement is documented, and the staged RIF snippet lists
  the entry.

### i.MX 9: RGPIO

**Which output.** Controller-owned pins set `IRQS = 1`, and the controller core binds
**`GPIOn_1` only**. Linux owns `GPIOn_0` and `ISFR[0]`, so a port shared with Linux never
asserts a line on the core that does not own the pin.

**Linux's probe** (decided: lock). `gpio-vf610` zeroes every `ICR` on the port at probe,
so a pin armed before it would stop interrupting. The pin's `ICR` is written with
`LK = 1`, which holds it until reset; the edge is therefore fixed, as it is on STM32MP2.
If the board shows that `LK` does not freeze `IRQC`/`IRQS` (on Kinetis `PORT_PCR` it
froze only bits 15:0), the fallback is to keep ports with controller interrupt pins from
Linux. Requiring Linux to probe first was rejected: an i.MX 95 M7 the System Manager
boots before the AP breaks it.

**Driver (D1.5).**

- `enable_edge`: one write, `ICR[n] = IRQC(edge) | IRQS | LK | ISF`, which also clears a
  stale flag. `disable_edge` writes `ICR[n] = 0`, which a locked `ICR` ignores until
  reset; the handler then records into a slot no wait is armed on.
- `gpio::InterruptHandler<GPIOn>` on `GPIOn_1`: read `ISFR[1]`, W1C what was read,
  record each pin. `ISFR[0]` is Linux's and is never touched. One binding per port.
- **Security (D1.6).** On i.MX 93 the CM33 runs non-secure behind the secure stage. The
  stage's pad record gains `icns`, which the pad claim ORs into the port's `ICNS`
  (`+0x14`, beside `PCNS`) in the same secure window, and the port's `GPIOn_1` line is
  routed non-secure. The record grew to 48 bytes, so the stage ABI is 2. On i.MX 95/952
  the System Manager programs neither register and the M7 is non-secure; the board run
  checks whether the M7 reaches `ICR`/`ISFR[1]` as reset leaves them.

### `consortium-cfg`

- **D1.4, resolver:** `ResourceKey::ExtiLine { controller, line }`, the controller from
  the owning core (CM0+ → 2, others → 1); the RIF renderer reads it from the key.
  `interrupt` on a CM0+ pin, and on a controller-core `mode = "flex"` pin, is
  `CFG0108`. A controller-core pin with `interrupt` and no `mode` is an input.
- **D1.7, emission:** the pin is assigned with `gpio::assign_interrupt` as
  `Assigned<'static, gpio::InterruptMode<peripherals::<PAD>>>`, and `Irqs` gains
  `EXTI1_<n> => gpio::InterruptHandler<peripherals::<PAD>>` or
  `GPIO<n>_1 => gpio::InterruptHandler<peripherals::GPIO<n>>` (once per port), with the
  NVIC priority set once per vector.
- Covered by the MP25 and i.MX 93 config snapshots and their generated-code trybuild,
  the i.MX 95 SCMI-backend lowering test, and diag cases for the CM0+ and flex rules.

## Steps

| ID         | Step                                                                                     | Status            | Tests                                                                                         |
| ---------- | ---------------------------------------------------------------------------------------- | ----------------- | --------------------------------------------------------------------------------------------- |
| `SUP-D1.1` | EXTI PAC blocks (`exti`, `exti_core`); RGPIO `ICR` restored                              | Done (2026-12-19) | `just pac-regen` reproduces the committed outputs                                             |
| `SUP-D1.2` | Port values and core controller as generator data; pad → line types                      | Done (2026-12-19) | `just test support host` for every chip feature                                               |
| `SUP-D1.3` | Shared `InterruptMode<P>`, `Input<'d, Async>`, `Wait`, `EdgeSlot`; MP2 EXTI driver       | Done (2026-12-19) | `EdgeSlot` and fake-register tests; trybuild: wrong line, wait on a blocking input            |
| `SUP-D1.4` | `ExtiLine { controller, line }`; RIF entry from the key; CM0+ and flex diagnostics       | Done (2026-12-19) | Diag UI tests; RIF snippet snapshot                                                           |
| `SUP-D1.5` | RGPIO `IRQS` + `LK`, `GPIOn_1` handler                                                   | Done (2026-12-19) | Fake-register tests (`ISFR[0]` left alone); trybuild: a `GPIOn_0` binding                     |
| `SUP-D1.6` | i.MX 93 `ICNS.NSE1` through the secure stage's pad claim                                 | Done (2026-12-19) | Stage host model and ELF tests; i.MX 93 config snapshot                                       |
| `SUP-D1.7` | Generated assignment type and `Irqs` entries; both public `on_interrupt` removed         | Done (2026-12-19) | cfg snapshots and generated-code trybuild                                                     |
| `SUP-D1.8` | Board runs: one edge per press, no re-entry, cancel-safe wait, and the i.MX checks above | Done (2026-12-22) | DK, FRDM-i.MX93: [SUP-D Runtime Runs](../verification/index.md#runtime-runs-sup-d) (`HIL D1`) |

Still open beside D1.8: `pac-test` row checks of the EXTI port values. Each of the DK's
and the FRDM-i.MX93's `Consortium.runtime.toml` declares an interrupt pin and passes
`csti check`; the FRDM-i.MX95 run waits on `SUP-D5.1` and a check of the M7's GPIO
grants. With `interrupt` refused on the CM0+,
nothing claims an EXTI2 line yet, so the controller in the key has no case to test
until the CM0+ gets a binding.

## Decisions

1. **What the manifest edge means:** the hardware edge, on both families (the i.MX lock
   forces it; on STM32MP2 it avoids per-wait writes to shared registers). `"both"`
   serves every `Wait` method; a single edge serves its own edge and the matching level,
   and the others return `gpio::Error::EdgeNotEnabled`.
2. **`IRQS = 1` for controller pins on i.MX:** settled by `gpio-vf610`'s source.
3. **Linux's probe on shared i.MX ports:** lock (`ICR.LK`); exclusion if the board shows
   the lock does not hold.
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
