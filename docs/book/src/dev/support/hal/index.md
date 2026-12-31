# HAL and PAC internals

The [driver reference](../../../content/reference/support/index.md) covers application-visible
behavior. This chapter describes the data and ownership behind those APIs.

## From a register layout to a driver

| Representation                      | Producer                                        | Consumer                                                              |
| ----------------------------------- | ----------------------------------------------- | --------------------------------------------------------------------- |
| Register block layouts              | `scripts/pac/parse_stm32.py` and `parse_nxp.py` | `gen_blocks.py` and chiptool                                          |
| Per-core instances, bases and lines | Chip dumps and `annotate_chips.py`              | Interrupt maps, HAL singleton generation and configuration resolution |
| Pad, mux and DMA request rows       | Family signal parsers                           | Typed pin and DMA implementations and manifest checks                 |
| Controller grants and aliases       | Memory and platform databases                   | Configuration analysis and generated initialization                   |

A register layout can serve several dies. The i.MX parser compares layouts
in 93, 95, 952 order. A matching later instance reuses the first definition.
The STM32 reference is MP25 CM33. The MP23 and CM0+ views can omit registers.
Distinct MP21 layouts have separate definitions. The selected PAC feature
mounts the matching block under the common Rust module name.

A generated HAL map associates a singleton with its addresses, interrupts and
clock key. The driver module supplies the implementation. A physical instance
therefore has a single Rust identity even when it can be reached through
several aliases. The PAC describes accessors, while the HAL retains ownership
and clock guards.

## Pin routing

`consortium-cfg/src/resolve/pins.rs` resolves a peripheral signal against
the selected family's mux data. Package information limits the pad set.
The configuration model records ownership separately from the physical
route. An enabled Linux consumer can reserve the same pad even when its
peripheral name differs.

Generated startup passes the selected mux and electrical settings through
the installed pad backend. An assigned handle carries the resulting hardware
configuration into the safe constructor. A raw constructor transfers that
proof to its caller. The [pin reference](../../../content/reference/support/pins.md) describes
the visible GPIO and bus behavior.

## Interrupts and DMA

A driver's `Instance::LINES` identifies its interrupt sources. The type-level
binding connects a handler to the line delivered to the core. On i.MX 95/952
a steered source has both an IRQSTEER input and an NVIC output. Several
inputs can share the same output. Masking just the input preserves the other
sources. The [IRQ check](../../verification/index.md#irq-check-sup-a3) measures
routing and interrupt counts on hardware.

The generated DMA request traits bind a channel to a driver and direction.
The typed constructor also checks the completion handler. One-shot transfers
latch completion until the waiting future observes it. Circular transfers
use interrupts to count laps, since a hardware position alone cannot
distinguish successive passes over the same buffer.

## STM32MP2 silicon cuts

The MP23/25 M33 startup rejects cut 1 (`REV_ID = 0x1000`). The register
and DMA assumptions describe cut 2. The CM0+ skips the revision check.
The [original measurements](../../stale/references/hal-decisions.md#stm32mp2-silicon-cuts)
record the FIFO and request differences.

## Evidence

A generated trait or passing compile test establishes that the binding is
available for a selected feature. It does not establish that the board
grants the resource or that the interrupt arrives. The [board checks](../../verification/index.md)
separate that evidence from the [host suites](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/support/assistance.md#validation).
