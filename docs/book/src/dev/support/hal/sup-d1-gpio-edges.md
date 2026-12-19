# SUP-D1: GPIO Edge Interrupts

**Status:** plan, 2026-12-19. Roadmap item: [`SUP-D1`](../../roadmap/support.md#sup-d-cross-cutting-runtime-and-complete-generated-trees).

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
  `ICR.IRQC`/`ICR.IRQS` and `ISFR[0..2]`.
- STM32MP2: `gpio::Lines {}` is empty. The register IR exists
  (`database/peri/stm32mp/exti_v1.yaml`, `exti_core_v1.yaml`, with `EXTICR`,
  `RTSR`/`FTSR`, `RPR`/`FPR` and `C1`–`C3` `IMR`), but `gen_blocks.py` does not list
  it, so there is no PAC module. The CM33 dumps carry `EXTI1`/`EXTI2` with one NVIC line
  per EXTI line (`EXTI1_0`…`EXTI1_15`, `EXTI2_0`…`EXTI2_15`); the CM0+ dump carries only
  `EXTI2` with the two grouped lines `EXTI2_L`/`EXTI2_H`.
- `consortium-cfg` already parses `interrupt` (`Edge`), validates it
  (`resolve/pins.rs`), claims `ResourceKey::ExtiLine(line)` on STM32MP2, and the RIF
  renderer emits `RIF_EXTI<n>_RESOURCE(line)`. Generated code hands the pin out as
  `Assigned<'static, InputMode>` and binds nothing.

### Defect found while reading: the EXTI claim ignores the controller

`ResourceKey::ExtiLine(u8)` is keyed by line number only, and the RIF renderer picks
the controller from the core (`EXTI2` for the CM0+, `EXTI1` otherwise). On the CM33,
GPIOZ pins are on `EXTI2`, not `EXTI1`, so:

- `PZ3` and `PA3` with `interrupt` are rejected as a conflict, though they use
  different controllers;
- a CM33 `PZ<n>` interrupt gets an `EXTI1` RIF entry, which grants the wrong line.

D1.4 fixes both by keying the claim on `(controller, line)`.

## Design

### The pattern: the handler masks, the future checks the mask

Both families use the Embassy pattern, which has no lost-edge window:

1. The future, on first poll, registers its waker, clears any stale pending flag for
   its pin, selects the edge, and unmasks the pin, in that order.
2. The handler reads its pending pins, restricted to the pins this core armed, **masks
   them and clears their flags**, then wakes their wakers. It never re-arms.
3. The future is ready when its pin is masked again (the handler ran), not when a
   flag is set, so a flag the handler already cleared is never missed and a spurious
   wake re-registers and returns `Pending`.
4. `Drop` masks the pin, so a cancelled wait (`select!`, timeout) leaves nothing armed.
   This mirrors the bell `LineWait` rule: disarm on drop, never acknowledge.

`wait_for_high`/`wait_for_low` check the level after arming and return at once if it is
already there; the edge waits (`rising`, `falling`, `any`) arm only. Level-sensitive
hardware modes are not used: RGPIO's logic-level IRQC would re-fire until the pad
changes, and EXTI has none for GPIO.

### Shared HAL (`consortium-hal`)

- A new mode marker `gpio::InterruptMode`, next to `InputMode`. The manifest's
  `mode = "input"` with `interrupt` assigns `Assigned<'d, InterruptMode>`; without
  `interrupt` it stays `InputMode`. That is what makes "`Input::new` only for a pin with
  `interrupt`" a type error rather than a runtime check, as the pin-assignment design
  requires.
- `__gpio_modes!` gains an `@async` arm: `Input<'d, Async>` with `is_high`/`is_active`,
  `InputPin`, `wait_for_*` inherent methods, `wait_for_active`/`wait_for_inactive`
  (polarity-aware, the Consortium API), and `embedded_hal_async::digital::Wait`. The
  chip HAL supplies the arm/disarm/check primitives on `RawPin`.
- `Input::new` takes the binding: `new(pin, _irq: impl Binding<I, H>)`. The pin's line
  `I` and handler `H` cannot come from the erased `RawPin`, so `InterruptMode` is
  generic: `InterruptMode<P>` over the pad singleton type, with `P: EdgePin` naming
  `type Interrupt` and `type Handler`. Generated code writes
  `Assigned<'static, InterruptMode<peripherals::PD3>>`; neither it nor the user names
  EXTI, as decided. `Input<'d, Async>` itself stays unparameterized by the pad (the
  `PhantomData<P>` is dropped after construction), so user signatures stay
  `Input<'_, Async>`.
- `embedded-hal-async` becomes a dependency of both chip HALs if it is not one already
  (Apache-2.0/MIT, `no_std`).

### STM32MP2: EXTI

**PAC (D1.1).** Add `("consortium-pac-stm32mp2", "exti")` and `"exti_core"` to
`gen_blocks.py`'s `BLOCKS`. MP21's EXTI layout must be checked against MP25's by the
existing per-die comparison in `parse_stm32.py`; if it differs, it gets
`exti_stm32mp21.yaml` and is mounted like `rcc`/`i3c`.

**Data (D1.2).** For each GPIO bank, which EXTI controller serves it and its `EXTICR`
port value; and which `CnIMR` bank belongs to this core. Neither is in the dumps, so they
go into a table in `gen_peripherals.py` beside the IRQ and DMA tables, with an RM
reference per row, and `just pac-test` checks every generated row against it:

| Fact (to confirm)                                     | Source to check                             |
| ----------------------------------------------------- | ------------------------------------------- |
| EXTI1 serves GPIOA–K, EXTI2 serves GPIOZ (MP25, MP23) | RM0457 EXTI chapter; Linux `stm32mp25*.dtsi` |
| The same split on MP21                                | RM0506                                      |
| `EXTICR` port encoding (A = 0, …; Z on EXTI2)         | RM0457; Linux `drivers/irqchip/irq-stm32mp-exti.c` |
| CM33 is `C2`, CM0+ is `C3` (A35 is `C1`)              | RM0457 EXTI "CPU interrupt mask" registers  |

The generator then emits, per GPIO pad, the EXTI line type it uses
(`impl_gpio_pin!(PD3, GPIOD, 3, EXTI1_3)`), and an `impl_exti!` per controller with its
base. `gpio::Lines` stays empty: the line belongs to the pad, not the port.

**Driver (D1.3).** A private `exti` module, no public type named EXTI:

- `RawPin` gains `controller` and the core's `IMR` view; arm = clear `RPR`/`FPR` bit,
  set `RTSR`/`FTSR` per requested edge, write `EXTICR` port select (once, at
  `Input::new`), set this core's `IMR`; disarm = clear `IMR`.
- `gpio::InterruptHandler<I>` for each `EXTI1_n`/`EXTI2_n` line type: read
  `RPR | FPR` for line _n_, clear `IMR` for it, clear both flags, wake the line's waker.
  One waker per EXTI line (not per port): the resolver guarantees one pin per line.
- **Shared registers.** `RTSR`, `FTSR`, `EXTICR`, `RPR` and `FPR` are shared with the
  A35 and the CM0+. Read-modify-write is correct only if RIF filtering makes the bits of
  lines this CID does not own read as zero and ignore writes; confirm that in RM0457's
  EXTI RIF section before relying on it. If it does not hold, `RTSR`/`FTSR` writes use
  a hardware semaphore or move into the RIF-configured boot stage, and this page gets a
  decision entry. `RPR`/`FPR` are write-1-to-clear and need no RMW.
- The CM0+ has only `EXTI2_L`/`EXTI2_H` and no PAC interrupt table, so it gets the
  driver but no typed binding: a `#[doc(hidden)]` `exti::on_grouped_interrupt(range)`
  for its hand-written vectors, and no `EdgePin` impl, so `Input::new` does not compile
  there. Generated code rejects `interrupt` on a CM0+ pin with a diagnostic rather than
  emitting a vector it cannot name.

### i.MX 9: RGPIO

**Which output.** Linux's `gpio-vf610` (used for i.MX 93/95) requests only the first
interrupt and leaves `ICR.IRQS = 0`, so every Linux-owned pin raises `GPIOn_0`. If the
controller core also used `GPIOn_0`, a shared port would assert a line the other core
must not clear, and one core would storm. So controller-owned pins set `IRQS = 1` and
the controller core binds **`GPIOn_1` only**. Confirm against `linux-imx`'s
`gpio-vf610.c` before D1.5 lands; if Linux uses both outputs, the decision changes to
excluding shared ports.

**Driver (D1.5).**

- arm = write `ISFR[1]` bit (W1C), then `ICR[n] = IRQC(edge) | IRQS(1)`; disarm =
  `ICR[n].IRQC = 0`; ready when `IRQC == 0`. `ICR` is per pin, so no RMW crosses pins.
- `gpio::InterruptHandler<GPIOn>` on `GPIOn_1`: `ISFR[1]` masked by this port's armed
  set (kept in `State`, since Linux pins never set `IRQS = 1` but the read must not trust
  that), disable `IRQC` for each, W1C, wake.
- **Security.** On i.MX 93 the CM33 hands over non-secure, and RGPIO interrupt control
  is filtered by `ICNS` (per output) beside `PCNS` (per pin). D1.6 adds `ICNS.NSE1` for
  every port with a controller interrupt pin to the generated secure stage's grant table
  (`emit/platform/imx93.rs`, `consortium-pmi-cmse`). On i.MX 95/952, confirm the M7's
  world and whether the System Manager configuration needs an entry for the interrupt
  output; if it does, `emit/platform/imx95.rs` stages it with the pin.

### `consortium-cfg`

- **D1.4, resolver:** `ResourceKey::ExtiLine { controller: u8, line: u8 }`, with the
  controller from D1.2's table (now in `consortium-data`, beside the signal map), the RIF
  renderer taking the controller from the key, and the `gpio_exti_conflict` diag test
  plus a new `PA3` + `PZ3` acceptance test. CM0+ `interrupt` becomes a diagnostic
  (next free `CFG` code in the GPIO range).
- **D1.7, emission:** a pin with `interrupt` is assigned as
  `Assigned<'static, gpio::InterruptMode<peripherals::<PAD>>>` (`assignment.rs`), and
  `Peripherals::bindings` adds one `Irqs` entry per distinct line among this core's
  interrupt pins (`EXTI1_3 => gpio::InterruptHandler<…>`, `GPIO2_1 => …`, deduplicated
  when two pins share an RGPIO port), with NVIC priority set once per vector as for the
  other drivers. The manifest edge is not baked into the type: it records intent and
  drives `Input::wait()` (below).
- Snapshots under `crates/consortium-cfg/tests/` for an MP25 CM33, an i.MX 93 CM33 and
  an i.MX 95 M7 manifest with one interrupt pin each, and the UI test that a
  `mode = "input"` pin without `interrupt` does not build `Input::new`.

## Steps

| ID         | Step                                                                                     | Tests                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| `SUP-D1.1` | EXTI PAC blocks (`exti`, `exti_core`); MP21 layout comparison                            | `just pac-verify`, `just pac-test`                                                     |
| `SUP-D1.2` | Bank → EXTI controller, `EXTICR` value and core `IMR` bank as data; pad → line types     | `pac-test` row checks; `just test hal host` for every chip feature                     |
| `SUP-D1.3` | Shared `InterruptMode<P>`, `Input<'d, Async>`, `Wait`; MP2 EXTI driver and handler       | Fake-register tests of arm/handler/drop order; trybuild: `Input::new` on `InputMode`, wrong binding |
| `SUP-D1.4` | `ExtiLine { controller, line }`; RIF entry from the key; CM0+ diagnostic                 | Diag UI tests; RIF snippet snapshot                                                    |
| `SUP-D1.5` | RGPIO arm/disarm, `GPIOn_1` handler, armed-set masking                                    | Fake-register tests, including a foreign `IRQS = 0` flag left untouched               |
| `SUP-D1.6` | i.MX 93 `ICNS` grant; i.MX 95 SM entry if needed                                         | Secure-stage grant snapshot; `tests/sm.rs`                                             |
| `SUP-D1.7` | Generated assignment type and `Irqs` entries; remove both public `on_interrupt`          | cfg snapshots; `csti check` on the melt-pot manifests                                  |
| `SUP-D1.8` | Board runs: one edge per press, no re-entry, cancel-safe wait                            | DK (MP25 PD-button or jumper), FRDM-i.MX93, FRDM-i.MX95, on the `SUP-C` runs          |

The fake-register tests follow the bell tests' shape (`bell/tests.rs`): drive the
handler and the future by hand against a heap-backed register block, and check the
ordering claims above one by one (a flag set before arming is cleared and not reported;
a flag set between arm and park wakes; a drop masks; a spurious wake stays `Pending`).

Docs as the steps land: `AGENTS.md` (GPIO no longer keeps a public `on_interrupt`;
the `Irqs` paragraph), the gap analysis entry, `pin-assignment.md` item 12, and the
support changelog.

## Decisions to take before D1.3

1. **What the manifest edge means.** Proposed: `interrupt` claims and binds the line;
   the edge is chosen per call, as `Wait` requires, and `Input::wait()` waits for the
   manifest's edge. The alternative, refusing other edges at runtime, adds an error
   path to `Wait` for no hardware reason.
2. **`IRQS = 1` for controller pins on i.MX.** Proposed above; depends on Linux's
   `gpio-vf610` using only the first output.
3. **Cross-core RMW on EXTI.** Depends on RIF write filtering; see the STM32MP2 driver
   section.

## Out of scope

- Wake from low power through EXTI or RGPIO (`SUP-D3`).
- Typed bindings for the CM0+ (no PAC interrupt table).
- Debounce: a user concern on controller cores, and `use.key`'s on the AP.
- DMA requests from GPIO edges (RGPIO's DMA IRQC values).

## Estimate

5–7 focused days: about a day each for D1.1–D1.2 and D1.4, two for D1.3 and D1.5
together (the shared async arm is written once), a day for D1.6–D1.7, plus the RM and
Linux reading in the fact tables. Board runs are on top and ride on the `SUP-C` runs.
