# Support assistance

See [HAL and PAC internals](hal/index.md) for register maps and ownership. Compare the matching driver in both
chip HALs before changing a public API. Shared traits belong in the
[kernel](https://github.com/consortium-rs/consortium/blob/main/AGENTS.md#contract-kernel).

## PAC regeneration

`consortium-pac-imx9` and `consortium-pac-stm32mp2` are generated `no_std` PAC crates.
Their chip features are `mimx93`/`mimx937`/`mimx95`/`mimx952` (default `mimx95`) and
`stm32mp21`/`stm32mp257` (default `stm32mp257`), respectively. `just pac-regen` regenerates every PAC output end to
end — chip dumps and IR under `crates/consortium-data/database/{chip,peri}/`, the
per-family pin-mux/DMA-request databases under `database/signal/` (from
`STM32_open_pin_data` and MCUX's `fsl_iomuxc.h`/eDMA headers), the PACs'
`interrupts/` and `peripherals/`, and the HALs' `src/peripherals/<chip>.rs` — from the
vendor submodules, with the pinned chiptool (`just setup-chiptool`).

**`just pac-verify` regenerates files in place.** It runs `pac-regen`, which deletes
and rebuilds `database/{peri,chip,soc,signal,platform}` before checking for differences
and untracked outputs. Check for local work in those directories first.

Document why each patch is needed. Put corrections the parsers cannot make in `scripts/pac/patches/<submodule>/` for
vendor headers, `scripts/pac/patches/ir/` for the IR and chip dumps (applied before the
interrupt/singleton generators), and `scripts/pac/patches/generated/` for the Rust.
Never hand-edit the outputs; add or update a patch and re-run.

ST and NXP ball maps are inputs to the PAC pipeline. Keep them out of the
generated outputs. The usual database formatting applies.

`database/chip/` is per core: what one real-time core reaches, with its interrupts and
clock handles. `database/soc/` is chip-wide: each instance once, with its address and block.
Use the second for anything Linux owns. Do not search the per-core maps for it, and do not
add a chip map for the application cores.

Check `scripts/pac/annotate_chips.py` when changing clock gates or interrupt
lines. Check the generated singleton tables in both HALs after changes to
chip maps. Coordinate signal, package and alias changes with the
[toolchain](../toolchain/assistance.md).

### Shared register layouts and singleton generation

- NXP reuses the earliest matching register layout in i.MX 93, 95, 952 order.
  STM32 uses MP25 CM33 as the reference. MP23 and CM0+ can omit registers.
  MP21 can have distinct layouts. Check every consumer before editing a shared
  layout. For a new variant check the generator's `BLOCKS` and PAC module
  selection together. Run `just pac-test` for layout coverage and DMA signal rows.
- Keep generated instance data in `scripts/pac/gen_peripherals.py` and driver
  behavior in the HAL's `impl_<driver>!` macros. Preserve the two exceptions
  in `consortium_hal::peripherals!`. Per-marker `defmt::Format` sections can
  exhaust the Mach-O section limit. An unmangled once-guard collides when
  configuration tests link both HALs.

## Driver review

- See [typed bindings](hal/index.md#interrupts-and-dma) and [pin routing](hal/index.md#pin-routing). Consume singletons, retain the
  peripheral lifetime and keep raw addresses inside the HAL. Test invalid
  pin and interrupt bindings with compile-fail fixtures.
- Match the public API across chip families where both support a feature.
  Preserve existing defaults and derive `defmt::Format` behind `defmt` on new
  public non-generic config, error and enum types.
- For [GPIO edges](../../content/reference/support/pins.md#gpio-ownership-and-edges), complete waits only on
  events recorded after arming. Linux can change mask bits. On i.MX preserve
  interrupt 0 for Linux and use interrupt 1 for firmware.
- Keep `Claim` alive through driver shutdown. Split halves each need a reference.
  Check denied access, partial construction, cancellation and final release.
  Preserve sleep clocks while an async driver waits for an interrupt.
- Check [platform access](pmi/index.md) for the controller. On CM7 check
  IRQSTEER routing before treating a peripheral interrupt as a direct NVIC line.
- Preserve typed DMA request and completion bindings. Test an invalid pairing
  and cancellation in addition to completion. Check the generated signal row
  and each driver's request bound together.
- For Type-A bells keep the HAL singleton and window checks separate from the
  core register protocol. Check generated vectors in
  [composition](../composition/assistance.md).

### DMA interrupt ownership

On i.MX bind the controller error vector once and keep a shared source enabled
until its last user drops. For i.MX 95 EDMA5_3 use `new_with_polled_errors`.
Its missing error vector requires polling, which keeps the executor awake.
STM32 HPDMA reports completion and errors on the channel vector.

For one-shot transfers arm completion and error interrupts once at setup.
The handler masks and wakes, and the future clears the flags. Re-enabling a
still-asserted source during polling can trigger repeated interrupts. Check
the [IRQ count](../verification/index.md#irq-check-sup-a3) in the DMA run.
Expect exactly one entry on STM32MP25 and at least one on i.MX.

## Platform management

Consult [platform management](pmi/index.md) and the [secure stage](../stale/secure-stage.md). Keep rate operations outside
`ClaimBackend`. Install or replace the backend only while no claims are live.

- On STM32MP2 check RIF access and restore the original gate bits on release.
- On i.MX 93 install the CMSE or all-secure register backend before claiming
  peripherals. Check the CCM root as well as the LPCG after Linux disables unused clocks.
- On i.MX 95/952 check the platform grants before gating a shared root. LPIT1
  can read BUSAON without permission to change it.

Check [board-specific limits](../verification/assistance.md#board-specific-limits)
before changing i.MX 93 secure grants or probing STM32MP2 peripherals.

### SCMI shared memory

Every window access is an aligned 32-bit volatile load or store, because the i.MX MU
SRAM is ECC-protected and a byte store becomes a read-modify-write; an odd-length
payload's last word is padded locally. `Smt::new` leaves `impStatus`/`impCrc` alone.
`Smt::with_check(region, SmtCheck::Crc32)` is for System Manager channels configured
`check=crc32`: it writes kind 3 and the CRC over header and payload, and verifies both
on the reply (`ProtocolError::SmtCheckMismatch`/`SmtCrcMismatch`). The CRC is the
System Manager's `CRC_Crc32` (IEEE CRC32, nibble table), implemented locally so the
controller core does not carry a 1–16 KiB table; its vectors come from that C code.
`try_recv_message` fences (`Acquire`) between seeing the free bit and reading the
reply. A message longer than the window is refused before anything is written; the
System Manager's 128-byte buffers take 104 (header plus 100 payload bytes), so a large
pinctrl request must be split to the window.

- In `transport.rs`, require an outstanding request before treating a free
  channel as a reply. Otherwise return `WouldBlock`. In `client/mod.rs` check
  protocol, message ID and token against the request. A blocking timeout
  leaves ownership with the platform. Subsequent calls return `ChannelBusy`
  until the platform releases the channel.
- In `client/pinctrl.rs`, keep NXP's `DAISY_ID` and `DAISY_CFG` in the same
  message. The platform forgets the ID between messages. A `CONFIG` write
  replaces the entire pad word, so read it with `PINCTRL_SETTINGS_GET` before
  applying a partial change. Test splits at the window boundary.

Exercise protocol changes against `consortium-pmi-scmi/tests/fake_server.rs`.

## Validation

- `just test support host` runs each chip feature separately, then SCMI
  and CMSE. For focused DMA, interrupt
  or pin trybuild runs, use `--no-default-features --features mimx95` on
  `consortium-hal-imx9` or `--no-default-features --features stm32mp25x` on
  `consortium-hal-stm32mp2`. Other chip selections compile out those tests.
- Use `just test kernel host` for shared provider traits. The support suite
  exercises the SCMI fake platform and CMSE model, including `tests/elf.rs`
  for veneers and the exit sequence. Use `just check-pmi-m` for target checks.

For MMIO, timing and routing changes, record outstanding
[board checks](../verification/assistance.md).
