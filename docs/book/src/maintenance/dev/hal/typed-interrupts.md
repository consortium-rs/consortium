# P2.6 Typed Interrupts with P3.1 `Peri<'d, T>`: Implementation Plan

_Written 2026-12-03, before implementation. Stage A, step 4 of the
[implementation order](implementation-order.md#stage-a-typed-hal-about-56-weeks)._

The two items land as one pass because both change every driver constructor in both chip
HALs. When this pass is done:

- an async driver cannot be built unless its interrupt is bound to its handler, so a
  missing forwarder becomes a compile error instead of an `.await` that never returns;
- the constructor unpends and enables its own line, whether that is an NVIC line or an
  IRQSTEER input;
- constructors take `Peri<'d, T>`, so `p.LPI2C1.reborrow()` can build a driver, drop
  it, and build it again with a different configuration;
- CAN, I2C, I3C, SPI and UART implement `embassy_embedded_hal::SetConfig`, so the
  shared-bus helpers work.

## Where things stand

These facts were checked against the tree at `3f940d6`.

- **Singletons are already `Peri`.** `consortium_hal::peripherals!` hands out
  `Peri<'static, T>`, and every constructor takes `Peri<'static, T>` and immediately
  discards it (`let _ = peri;`). Changing `'static` to `'d` is therefore mostly a
  signature change. The real work is making `Drop` correct: once the singleton can come
  back, a dropped driver must leave the block disabled and its line masked.
- **Interrupts are bound by convention.** Each module exports
  `on_interrupt::<T>()` (and `on_buffered_interrupt::<T>()` for UART), and the
  application's `#[interrupt]` function calls it. Nothing checks the binding. Only the
  time drivers, `irqsteer::enable` and STM32MP2 LPTIM (`lptim.rs:547`) enable a line
  themselves. For I2C, `consortium-cfg` generates the vector and the NVIC enable
  (`components/peripheral.rs`). For every other driver the application has to do both.
- **Lines are already data.** Since P2.7, each `Instance` carries
  `const LINES: Lines`, with one `Option<Line>` per signal. A `Line` is `Nvic(n)` or
  `Steered { input, output, line }`. The new binding is built on this.
- **Driver shapes are inconsistent.** Some drivers are generic over the instance
  (STM32MP2 `I2c<T>`, `Adc<T>`, both `Timer<T>`, `Lptmr<T>`, `LowPowerTimer<T>`).
  Others erase it (i.MX 9 `I2c`, both `Uart`/`Spi`/`Can`/`I3c`/`Gpio`/`Watchdog`).
  Every driver has one constructor, and that driver exposes both blocking and async
  methods.
- **Some lines are shared.** All channels of one eDMA controller share its error line
  (for example, line 95 for every i.MX 95 `DMA3_CH*`). Each IRQSTEER output serves up to
  64 inputs. On STM32MP2, a general-purpose timer's line is named by both `impl_tim!`
  and `impl_tim_driver!`, but those are two drivers of one instance and only one can
  own it.
- **Embassy's `interrupt_mod!` does not fit as is.** In `embassy-hal-internal` 0.5 it
  re-exports `cortex_m_rt::interrupt` and `crate::pac::Interrupt`. Our HALs re-export
  the chiptool PAC's own `interrupt` attribute instead. Embassy's macro also has no
  concept of a steered source.

## Decisions

All six were settled on 2026-12-03, and the first three were confirmed by the
maintainer that day.

1. **Fork `interrupt_mod!` into `consortium-hal`** _(decided; implemented as the traits
   plus `typelevel_interrupts!`, see [Design](#consortium-hal))_, as was already done
   with `peripherals!`. The fork keeps Embassy's public shape (`typelevel::Interrupt`,
   `Handler<I>`, `Binding<I, H>`, `InterruptExt`, `Priority`, `bind_interrupts!`) but
   re-exports the PAC's attribute macro. The alternative is to depend on Embassy's
   macro and add a `cortex-m-rt` re-export shim. That shim would give us two
   `interrupt` attributes, and steered sources would still need a second path.
2. **Add `Blocking` / `Async` mode typestate** _(decided)_. `new_blocking(peri, …)`
   takes no binding and returns `I2c<'d, Blocking>`. `new(peri, Irqs, …)` returns
   `I2c<'d, Async>`. The `embedded-hal-async` impls exist only on `Async`. Without the
   typestate, every constructor would need a binding, including those of polling-only
   users. Drivers with no blocking path (`BufferedUart`, both `Can`) get only the
   binding form.
3. **Remove the public `on_interrupt::<T>()` free functions** _(decided)_. This is
   pre-release, so no shim is needed. `bind_interrupts!` becomes the only way to reach a
   handler. Code that has to call a handler by hand can call
   `<InterruptHandler<T> as Handler<_>>::on_interrupt()`, which is `unsafe`, as it is in
   Embassy. The GPIO `on_interrupt::<T>(pending_mask)` stays as it is, because GPIO has
   no async path until P3.2.
4. **Steered sources bind to their output's typelevel interrupt.** A steered instance's
   `type Interrupt` is the IRQSTEER output that carries it (`IRQSTEER_3` on the i.MX 95
   CM7). The user binds `IRQSTEER_3 => spi::InterruptHandler<LPSPI9>`, and the generated
   vector calls every handler bound to it. The constructor enables the source through
   `irqsteer::enable(Steered)`, which unmasks the input and enables the output and its
   NVIC line. Status-word dispatch, which calls only the asserted inputs' handlers, is an
   optimisation left to P2.8. This works today because every `State::on_interrupt` acts
   only on flags that are both enabled and asserted. Step 3 audits that property per
   driver.
5. **Priority is not the constructor's job.** As in Embassy, constructors unpend and
   enable but leave the priority alone. Generated `init()` keeps setting `0x80` on the
   lines it binds, under the existing `Config::nvic` knob, and users can call
   `InterruptExt::set_priority`.
6. **Out of scope, unchanged:**
   - The time drivers keep their sealed, `init()`-generated vectors.
   - Doorbell vectors call `consortium_core::bell::service_interrupt::<…>()`.
     The chip HAL's doorbell constructors consume `Peri<'static, …>`
     because a doorbell lives as long as its transport.
   - `Endpoint` singletons stay `'static`.
   - STM32MP2 `Can::new` stays `unsafe` until its message-RAM window has a singleton.
   - The STM32MP25 CM0+ has an `IPCC2` singleton and supplies its own vector,
     since the PAC lacks that core's interrupt table.

## Design

### `consortium-hal`

_Implemented (steps 1 and 2, 2026-12-04)._ The fork keeps the traits in
`consortium-hal` once and has each chip HAL declare only its line types, rather than
having one macro generate a whole `interrupt` module per HAL:

- **`interrupt::typelevel`.** `unsafe trait Interrupt { const IRQ: Irq }` with
  enable, disable, pend and priority methods; `Handler<I>`;
  `unsafe trait Binding<I, H>`; and `unsafe trait InterruptSignal<S>`, described
  under the generator below. `InterruptExt` gives the same methods on any
  `InterruptNumber`, such as a PAC `Interrupt` variant.
- **`typelevel_interrupts!(crate; NAME, …)`.** Declares one uninhabited type per
  line. Each type's number is `crate::interrupt::Interrupt::NAME as u16`, which is the
  PAC's own value.
- **`impl_signals!(crate, module, INSTANCE, { field: line => TYPE, … })`.**
  Implements `InterruptSignal<crate::module::signal::field>` for the instance, and
  asserts at compile time that `TYPE::IRQ == line.cpu_line()`.
- **`lines!` emits a `signal` module** with one uninhabited marker per field
  (`i2c::signal::irq`), and `lines_value!` accepts and ignores the `=> TYPE` suffix.
- **`bind_interrupts!($hal; struct Irqs { NAME => H1, H2; … })`.** It defines
  `#[unsafe(no_mangle)] extern "C" fn NAME()`, as Embassy does, so it does not depend
  on either `#[interrupt]` attribute. The vector calls each handler in order, and the
  macro implements `Binding` for each pair. A `#[cfg]` on an entry gates the vector
  and its bindings together. Each HAL wraps the macro as its own `bind_interrupts!`,
  which passes `$crate`.
- **`mode` module.** Sealed `Mode`, `Blocking`, `Async`.

Each chip HAL now has a hand-written `interrupt` module. It re-exports
`Interrupt::{self, *}` and `InterruptExt`, and its `typelevel` module combines the
generated types with the binding traits. It also holds `enable_line(Line)`, which
unpends and enables an NVIC line or calls `irqsteer::enable` for a steered source, and
`disable_line(Line)`, which masks the NVIC line or only the IRQSTEER input. A steered
line panics where IRQSTEER is unavailable: on STM32MP2 and on i.MX 93. The generated
maps never hold one there.

With `rt`, the HAL root re-exports `cortex_m_rt::interrupt` (the attribute only)
instead of the PAC's `interrupt`, which also carried an `interrupt` type alias that
`mod interrupt` now replaces. This needs an optional `cortex-m-rt` dependency, which
was already in the graph through the PAC. Existing `use <hal>::interrupt;` plus
`#[<hal>::interrupt] fn NAME()` code keeps working, because the attribute's
`interrupt::NAME` check resolves to the re-exported variant.

### The generator (`gen_peripherals.py`)

_Implemented (step 2)._

- Each `peripherals/<chip>.rs` gets
  `pub mod typelevel { typelevel_interrupts! { crate; … } }`, listing
  `gen_interrupts.usable_irqs` of the same dump. The list therefore matches the PAC
  enum, and for MP23 it is the subset of MP25's table that the MP23 dump has.
- Each line entry is now `field: Line::… => TYPE`, where `TYPE` is the PAC's name for
  the line the core takes the source on: its own line, or its IRQSTEER output's. A
  line the PAC table does not hold fails the run.
- Each `impl_<driver>!` arm forwards its list to `impl_signals!`, so every instance
  implements `InterruptSignal` for each signal that reaches this core.
- `just pac-test` checks the `typelevel` list against the PAC table, and each entry's
  type against the dump's name for its CPU line.

### Driver traits

For each signal its async path services, a driver names the signal marker. The bound
is satisfied only when that line reaches this core (step 3):

```rust
pub trait Instance: SealedInstance + PeripheralType {
    const LINES: Lines;
}

pub struct InterruptHandler<T: Instance> { _t: PhantomData<T> }
impl<T: Instance + InterruptSignal<signal::irq>> Handler<T::Interrupt> for InterruptHandler<T> {
    unsafe fn on_interrupt() { T::state().on_interrupt(T::regs()) }
}
```

If an instance has no line on this core, it has no async constructor. That is a compile
error, not a hang. A block with several serviced signals gets one handler per signal.
Its async constructor takes a single
`impl Binding<<T as InterruptSignal<signal::a>>::Interrupt, HA> + Binding<…>` value. One
`Irqs` struct satisfies both bounds, as in embassy-stm32's timers. A driver may name the
combination with a blanket trait (`trait InterruptInstance: Instance +
InterruptSignal<signal::irq> {}`) to keep its signatures short.

### Driver shape

- **Lifetimes.** Every driver gets a `'d` lifetime: `I2c<'d, M>`, `Uart<'d, M>`,
  `Timer<'d, T>`, `DmaChannel<'d, D, M>`, and so on. Each driver keeps its current choice
  of generic or erased instance, because the P2.5 DMA methods need `T` on drivers that
  have DMA paths. Generic drivers retain the lifetime with `Peri<'d, T>` or
  `PhantomData<&'d mut T>`. Erased drivers store `PhantomData<&'d mut ()>` beside
  their register handles. _Changed with I2C:_
  the async constructor stores the line it enabled as `line: Option<Line>` (`None` for
  `Blocking`), and `Drop` disables that, so no `&'static Info` is needed for the lines.
  A driver whose erased handles do not fit in its struct can still add `Info`.
- **Constructors.** `new_blocking(peri, …)` and
  `new(peri, _irqs: impl Binding<…>, …)`. The async constructor calls `enable_line`
  after the block is configured and its interrupt enables are cleared. A constructor
  that takes a `Config` returns `Result<Self, ConfigError>` and touches nothing on error
  (I2C: `ConfigError::FrequencyOutOfRange`, where the old code clamped silently and, on
  i.MX 9, turned a too-fast rate into the slowest one). The handler is
  `InterruptHandler<T>`, bounded `T: Instance + InterruptSignal<signal::field>` only
  where it is used, so an instance with no line on this core still builds blocking.
  _Changed with DMA:_ the mode parameter has no default on any driver. `new` lives
  only in the `impl … X<'d, …, Async>` block and `new_blocking` only in the `Blocking`
  one, so `DmaChannel::new(p.CH, Irqs)` infers `Async` with no annotation, while a
  signature naming the type spells its mode (`&mut DmaChannel<'_, D, Async>`).
- **`Drop`.** Disable the block, clear its interrupt enables, and call `disable_line` on
  every line the constructor enabled. Split drivers (`UartTx`/`UartRx`, `CanTx`/`CanRx`)
  keep a reference count in `State`, and the last half to drop does the cleanup.
  `BufferedUart::new` takes static receive storage. `BufferedUart::with_buffer`
  accepts a borrowed ring for the duration of a synchronous callback. The last
  half clears the ring pointer from `State`, and a guard outside the callback
  also clears it on exit if either half was forgotten.
- **`SetConfig`.** Add `embassy-embedded-hal` (MIT OR Apache-2.0,
  `default-features = false`, `no_std`). Implement it for `I2c`, `Spi`, `Uart` and
  `BufferedUart` in both HALs. Each implementation disables the block, reprograms it,
  re-enables it, and returns `ConfigError` for an unreachable rate. I2C gets a `Config`
  struct for the first time: `i2c::Config { frequency, timeout }`. `clock_hz` stays a
  constructor argument stored in the driver until P2.3 reads clock rates live.
- **i.MX 93 LPCG.** The `ungate` calls in constructors stay as they are. P6.3 moves
  them into the secure stage.

### Per-driver scope

The bindings column is the starting point. Step 3 confirms each entry against the
driver's `on_interrupt`.

| Driver                             | Async binding(s)                                                                 | `'d` only | `SetConfig` |
| ---------------------------------- | -------------------------------------------------------------------------------- | --------- | ----------- |
| I2C (both)                         | `irq`                                                                            |           | Yes         |
| SPI (both)                         | `irq`                                                                            |           | Yes         |
| UART, BufferedUart (both)          | `irq` (separate `InterruptHandler` / `BufferedInterruptHandler`)                 |           | Yes         |
| CAN (i.MX FlexCAN, STM32MP2 FDCAN) | i.MX `irq` (`error` is not serviced); MP2 `it0` (`ILS` routes every group there) |           | Yes         |
| I3C (both)                         | `irq` (i.MX `wakeup` is not serviced)                                            |           | Yes         |
| DMA channels (both)                | `ch`; i.MX also binds the controller's shared `error` line                       |           |             |
| LPTIM (MP2), LPTMR (i.MX)          | `irq`                                                                            |           |             |
| ADC (both)                         | MP2 `irq`; i.MX `eoc` for regular conversions                                    |           |             |
| Timer and its modes (both)         | none: MP2 modes poll (P4.6), i.MX capture is DMA-backed                          | Yes       |             |
| GPIO, watchdog (both)              | none (GPIO edges are P3.2)                                                       | Yes       |             |

### GPIO, watchdog, and timer lifetimes

GPIO ports and their pins share the singleton lifetime. Taking a pin borrows
the port handle only for the call, so separate pins can be used together.
Timer modes and DMA ring buffers carry the timer's lifetime through conversions.
On STM32MP2, `Timer::free` is available for an owned singleton because it
returns a raw PAC handle without a lifetime parameter.

When a reborrow ends, GPIO pins retain their configured mode and latched output
level, and running watchdogs continue counting. Dropping a general-purpose timer
stops its counter, including when a PWM or capture mode owns the timer. Channel
configuration stays programmed, and DMA stream wrappers run their own cleanup
on drop.

### DMA interrupt ownership

On i.MX, bind each channel's `InterruptHandler<Channel>` to its completion vector
and bind `<Channel as dma::Instance>::ErrorHandler` once to its controller's
error vector. The error handler visits the controller's live async channels,
records their errors before acknowledging them, and wakes their waiters.
A shared eDMA completion or error source stays enabled until its last channel
drops. For i.MX95 EDMA5_3, the chip map has completion inputs but no error
source, so `new_with_polled_errors` uses the completion binding and checks for
errors on each poll. STM32MP2 HPDMA carries completion and errors on the
channel's one vector.

Blocking DMA channels support finite polling transfers. Circular DMA requires
the async channel because the interrupt handler keeps track of buffer laps.

## Downstream changes

- **`consortium-cfg`.** `Peripherals::vectors` stops emitting bare `#[interrupt]`
  functions for I2C. It emits `bind_interrupts!(pub struct Irqs { … })` into
  `consortium.gen.rs`, one entry per manifest-owned I2C line. `Peripherals::nvic` stops
  enabling those lines, because the constructor now does that, and only sets their
  priority. Update the UI tests in `tests/ui/portable/` and the snapshots.
  Generating `Irqs` for every other driver is P2.8, which becomes a matter of adding
  rows to that table.
- **`consortium-ipc-transport-uart`.** The chip re-exports and the documentation
  example use `BufferedUart::new(p.USART2, Irqs, …, RX_RING.init(…))`. The
  re-exported driver and its halves carry the peripheral borrow lifetime.
- **`consortium-ipc-transport-fdcan-embedded`.** `CanBusTx`/`CanBusRx` become
  `CanBusTx<'d>`/`CanBusRx<'d>`, and the `split()` helpers take a `Can<'d, Async>`, which
  only a binding can build. _Done with CAN._
- **`consortium-runtime-mcu`.** Check its re-exports and its `static_buf!` docs against
  the new buffer lifetimes.
- **melt-pot.** `dma_check.rs` (all three boards) and `irq_check.rs` (i.MX 95) replace
  their hand-written `#[interrupt]` functions and `nvic::enable` calls with
  `bind_interrupts!`. They keep `steal()` only where a check deliberately builds a
  second handle.
- **Docs.**
  - AGENTS.md: "Peripheral Singletons", the HAL paragraphs, and "Interrupts are the
    application's" in both HAL `lib.rs` files.
  - The HAL index's "common shape" section.
  - The status of P2.6 and P3.1 in the gap roadmap and in step 4 of the
    implementation order.

## Steps

All the steps go in one PR as an ordered series of commits, like #91–#93. Each commit
builds for the host and for the M-core targets (`just linux-full`) on its own.

1. **`consortium-hal` machinery** (about 1 day; _done 2026-12-04_). This covers the
   interrupt fork,
   `bind_interrupts!`, `mode`, and host tests for the expansion. Both HALs mount
   `pub mod interrupt` and implement `enable_line`/`disable_line`. No driver changes yet.
2. **Generator** (about 0.5 day; _done 2026-12-04_). Emit the `typelevel_interrupts!`
   list and the line types in `impl_*!`, regenerate all six maps, and add the `pac-test`
   cross-check. `just pac-verify` must stay clean.
3. **Driver pass** (about 3–4 days). Work in table order, one commit per driver per HAL,
   and start with I2C because `consortium-cfg` depends on it. _I2C done 2026-12-04, in
   both HALs and in one commit with its step 4 share, since removing
   `i2c::on_interrupt` breaks the generated vectors. Its spurious-call audit passed: both
   handlers act only on flags that are enabled and asserted. `SetConfig` comes from
   `embassy-embedded-hal` 0.6.0, whose crates.io release still depends on
   `embassy-hal-internal` 0.4, so the lockfile carries both 0.4 and 0.5._ Each commit covers the
   lifetime, the mode split, the binding, `Drop`, and `SetConfig` where the table lists
   it. It also includes the downstream crate that uses the driver: the UART transport
   with UART, and the FDCAN glue with CAN. It also records the result of the
   spurious-call audit from decision 4. For UART, both HALs check the active mode
   before accessing registers on a shared vector. Plain RX and TX service only
   asserted, enabled sources. Buffered RX drains only on enabled RX-ready and
   handles overrun under the same RX interrupt enable. _SPI done 2026-12-05, in both
   HALs, as `Spi<'d, M>` (both erased; no DMA methods yet). Its spurious-call audit
   passed: both handlers act only on flags that are enabled and asserted. A frequency
   below the slowest divider is now `ConfigError::FrequencyOutOfRange`; it used to
   clamp and run faster than asked. A frequency above the fastest still runs at the
   fastest, which stays within the request. The i.MX 952 LPSPI9, steered through
   `IRQSTEER_11`, links with its binding. I3C and CAN done 2026-12-05, in both HALs, as
   `I3c<'d, M>` and `Can<'d, M>` (erased), with the FDCAN glue. Neither has a steered
   instance on any chip. Their spurious-call audits passed: the I3C handlers act only on
   enabled, asserted sources, and the CAN handlers do that and, like UART's, also return
   unless an async driver is live, since a disabled FlexCAN or an M_CAN left in `INIT`
   is not a register file worth reading. CAN keeps its line and half count in `State`
   because its halves split; the last half dropped disables the controller and the line.
   I3C's `clock_hz` moved out of `Config` into the constructor, and `set_timeout` became
   `Config::timeout`, as for SPI. A CAN bit rate the prescaler cannot reach is now
   `ConfigError::BitrateOutOfRange`; it used to clamp. The i.MX error and wakeup lines
   and the MP2 `it1` line stay unbound, because no handler services them. DMA,
   LPTIM/LPTMR and ADC done 2026-12-05; i.MX eDMA errors go to a controller-level
   handler, and a shared error source stays enabled until its last channel drops.
   The mode parameter then lost its default on every driver: `new` lives only on
   `Async` and `new_blocking` only on `Blocking`. GPIO, watchdog and timers (the `'d`
   only tier) done 2026-12-05; a dropped timer stops its counter, and MP2 `Timer::free`
   needs an owned singleton. Step 3 is complete._
4. **`consortium-cfg`** (about 0.5 day). Generate `Irqs` for I2C, drop the I2C NVIC
   enable, and update the UI tests and snapshots. _Done with I2C in step 3._ What is left
   is anything the other drivers add.
5. **Examples and docs** (about 0.5 day). _Done 2026-12-05. melt-pot's `dma_check.rs`
   on all three boards binds through `bind_interrupts!`, and the i.MX 95 `irq_check.rs`
   binds its ten IRQSTEER output vectors the same way. AGENTS.md, both HAL `lib.rs`
   docs, the HAL index, the implementation order and the gap roadmap describe the
   finished state._
6. **Hardware run** (about 1 day). See the next section. _Run 2026-12-05
   ([log](../../log/dec-5-typed-interrupts.md)). MP25 and i.MX 93 passed: the DMA
   vectors bound through `bind_interrupts!` ran once each, and an async I2C driver
   built from the generated `Irqs` resolved a NACK probe through its interrupt. Its line
   was masked before construction and after each drop, and it did the same after a
   reborrow and `set_config` to 400 kHz. On i.MX 95 the DMA check passed, but the M7's
   first LPI2C1 access was a BusFault: the RPMsg System Manager configuration does not
   grant it. That check moves to stage C (step 11 of the implementation order). A
   re-run without it passed the IRQSTEER check: all ten output vectors, bound through
   `bind_interrupts!`, ran once for their forced inputs._

The total is 6–7 days, at the top of the roadmap's 5–7-day estimate, because the
`Drop` work for reborrowing was not counted there.

## Tests

- **Compile-fail tests.** The constructor doctests cover missing and wrong-instance
  bindings. The `tests/interrupt_trybuild.rs` suites cover driver modes and lifetimes.
  Each of these must fail to compile:
  - an async constructor with no binding;
  - a binding to another instance's handler;
  - an async method called on a `Blocking` driver;
  - a driver used after the `reborrow()` it came from has ended;
  - an async constructor for an instance whose line does not reach this core.
- **Host unit tests.** Use the existing fake-MMIO pattern. Cover the `bind_interrupts!`
  expansion with several handlers on one interrupt; `enable_line`/`disable_line` on a
  steered line (input masked, output left enabled); and the reference count on split
  drivers.
- **`just pac-test`.** It checks typelevel names against lines.
- **The focused bundles:** `just test ipc host`, `cargo test -p consortium-cfg`, and the
  UART/FDCAN transport commands from AGENTS.md (the FDCAN one with and without default
  features).

## Hardware run

Use the melt-pot bring-up on each board, built with `csti build` in the full container
image, with md5 checked after `sync`:

- **All three boards:** the DMA check, now going through `bind_interrupts!`. Build one
  async driver from the generated `Irqs` (I2C where the board's manifest owns one, or
  the async UART). Then do a reborrow round trip: build the driver, transfer, drop it,
  rebuild it through `set_config` at another rate, and transfer again.
- **FRDM-i.MX95:** `irq_check.rs` binds a handler to an IRQSTEER output and forces its
  input through `CHn_SET`. No steered source can run a driver end to end yet, because
  the RPMsg SM config grants the M7 no DMA5_3 channel. The run report must say this was
  not covered.

The async driver is I2C on every board, with no device and unmuxed pads, so each probe
must end in an error the driver only sees through its interrupt
(`mcu/src/i2c_check.rs`, `HWCHK-I2C` lines). The instances are ones Linux's device tree
leaves alone: I2C1 on MP25 and LPI2C2 on i.MX 93. i.MX 95's LPI2C1 was tried and is
deferred to stage C.

## Risks

- **`Drop` on split and buffered drivers.** This is the one place where getting the
  reborrow wrong is unsound rather than merely awkward. The reference count and the
  buffer-pointer clearing need review on their own.
- **Shared-line handlers.** Calling every handler bound to an IRQSTEER output is correct
  only if each `on_interrupt` ignores flags it did not enable. The audit in step 3 is the
  check for that. A handler that fails it needs fixing before it can be bound to a
  shared line.
- **Generated-code churn.** Every `peripherals/<chip>.rs`, every `consortium.gen.rs`
  and the cfg snapshots change. Review them as regenerated output, not by hand.
