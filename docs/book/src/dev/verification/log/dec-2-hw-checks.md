# STM32MP25 and i.MX 93, December 2, 2026 (Hardware Checks for Phase 2)

Phase 2 of the [HAL gap roadmap](../../stale/references/embassy-gap.md) left four questions that
only a board could answer. They were run on an STM32MP257F-DK (bought February 2026,
OpenSTLinux default TF-A/OP-TEE) and an FRDM-i.MX93 (`imx93-11x11-lpddr4x-frdm`), each
from the melt-pot bring-up firmware (`Consortium.bringup.toml`).

Every read comes from the **controller core's own firmware**, logged with `defmt` over
the `consortium-dbg` ring and decoded on the AP. A debugger would not do: it reads as the
debug domain, which RIF and TRDC let through, so it says nothing about what the core
itself can reach. The checks were temporary code in each `mcu/src/main.rs`, placed after
`init()` (the ring only exists from then on); none of it is kept. `hw_rd`/`hw_wr` below are
plain `read_volatile`/`write_volatile` of a 32-bit register.

## Open Items

1. ~~**i.MX 93 GPIO driver.** `consortium-hal-imx9`'s `gpio` never clears a pin's `PCNS`
   bit, so on today's secure CM33 a `Pin` is silently inert (Step 4).~~ The secure
   stage's pad claim sets it; P6 passed in the [Dec 21 run](dec-21-platform-runs.md).
2. ~~**i.MX 93 secure stage, then non-secure user code** (roadmap P6.3). The CM33 can grant
   its own non-secure access in TRDC (Step 6)~~, done as `SUP-C2` (2026-12-21). The
   WAKEUPMIX and NICMIX grants still revert when TF-A reinitializes those domains, so
   suspend is unsupported.
3. ~~**STM32MP2 cut 1 check in `init()`**, landing with P2.5 (Step 1).~~ Landed
   2026-12-03, M33 only; passed on this DK in the [Dec 3 run](dec-3-dma-irq.md).

## Step 1: Which STM32MP25 Silicon Cut

ST's sources switch on `STM32MP25XX_SI_CUT1_X`: HPDMA requests 166–183 do not exist on
cut 1, and USART FIFOs are 16 deep instead of 64. The question was whether the M33 can
read the device revision, and what the DK reports.

```rust
let idcode = unsafe { core::ptr::read_volatile(0x4A01_0000 as *const u32) }; // DBGMCU_IDCODE
```

```text
HWCHK1 DBGMCU_IDCODE=0x20006505 REV_ID=0x2000 DEV_ID=0x505 core="cm33"
```

`DEV_ID` `0x505` is the MP25 die. ST's CMSIS header defines cut 1 as
`IS_DEVICE_REV_A()`, `REV_ID == 0x1000`, so this board is **cut 2**, and DBGMCU is
readable from the non-secure M33.

**Decision:** support cut 2 only. HPDMA 166–183 become ordinary requests, the UART may
assume 64-entry FIFOs, and the STM32MP23/25 `init()` will refuse a cut 1 chip once at
boot rather than misbehave later.

## Step 2: Can the M33 Read the Clock Tree

On STM32MP2 the flexgen channels and PLLs are RCC local resources owned by CID1 (TF-A,
OP-TEE). RM0457 says a denied access is read-as-zero, so P2.3's plan to read kernel
clocks live depended on those reads not being filtered for the M33 (CID2). Channel 0 is
the M33's own bus clock, so its enable bit must read 1 if the read is real.

```text
HWCHK2 ch=0 XBAR=0x00000040 sel=0 en=true PREDIV=0x00000000 FINDIV=0x00000042 core="cm33"
HWCHK2 ch=9 XBAR=0x00000048 sel=8 en=true PREDIV=0x00000000 FINDIV=0x00000040 core="cm33"
```

Channel 0 is PLL4 (source 0) ÷1 ÷3, 1200 / 3 = 400 MHz, exactly TF-A's
`FLEXGEN_CFG(0, XBAR_SRC_PLL4, 0, 2)`. Channel 9 (USART3/5) is `HSI_KER` (source 8) at
64 MHz. `FINDIVxCFGR` bit 6 is the enable; the divider is bits 5:0 plus one.

**Conclusion:** the reads are not filtered, so a generated `frequency()` can read the
live registers, as ST's own M33 HAL does.

## Step 3: Can the i.MX 93 CM33 Mux Its Own Pads

Under Pin Assignment option A, generated `init()` applies the manifest's pins. On i.MX 93
that only works if the CM33 can write IOMUXC under the default TRDC setup, and if Linux
leaves pads it does not claim alone. The test pad was `GPIO_IO04` (mux `IOMUXC1 + 0x020`,
pad control `+ 0x1D0`), written through the non-secure alias `0x443C_0000` and read back
through both aliases.

```text
HWCHK3 before NS mux=0x1 ctl=0x2 | S mux=0x1 ctl=0x2 core="cm33"
HWCHK3 after-write NS mux=0x0 ctl=0x11e | S mux=0x0 ctl=0x11e core="cm33"
```

The write landed. A later run, about nine minutes on with Linux fully booted, still read
the earlier value before writing:

```text
HWCHK3 before NS mux=0x0 ctl=0x11e | S mux=0x0 ctl=0x11e core="cm33"
```

**Conclusion:** the CM33 muxes its pads with plain register writes, and Linux does not
reset unclaimed pads.

## Step 4: Why the GPIO Pin Would Not Move

The same check then drove the pad from `GPIO2` pin 4 with the HAL (`Gpio::new` →
`pin(4).into_output` → `set_high`/`set_low`). Every `is_high()` read `false`, and the
port's registers showed the direction write had never landed:

```text
HWCHK3b PCNS=0x3fffffff PCNP=0x3fffffff PDOR=0x0 PDIR=0x0 PDDR=0x0 PIDR=0x0 core="cm33"
HWCHK3c PDDR after NS write=0x0 after S write=0x0 LOCK=0x0 core="cm33"
```

Reads worked and nothing faulted, the clock gate was open (the driver opens GPIO2's
LPCG), the lock was clear, and the pin was marked non-secure, which looked like it should
allow access. NXP's TF-A TRDC config (`imx-atf` `lf_v2.12`,
`plat/imx/imx93/trdc_config.h`) grants the M33's domain read-write access to GPIO2 for
secure accesses, the same grant IOMUXC has. So a plain "not allowed" did not fit.

The other ports behaved the same:

```text
HWCHK3d GPIO1 PCNS=0xffff PDDR NS=0x0 S=0x0 core="cm33"
HWCHK3d GPIO3 PCNS=0xffffffff PDDR NS=0x0 S=0x0 core="cm33"
HWCHK3d GPIO4 PCNS=0x3fffffff PDDR NS=0x0 S=0x0 core="cm33"
HWCHK3d GPIO2 ICNS=0x3 core="cm33"
```

`PDDR` reading 0 on every port was the clue. Linux drives outputs on two of them:

```text
gpiochip0: 30 GPIOs, parent: platform/43810000.gpio, 43810000.gpio:
 gpio-8   (                    |spi2 CS0            ) out hi ACTIVE LOW
gpiochip1: 32 GPIOs, parent: platform/43820000.gpio, 43820000.gpio:
 gpio-7   (                    |regulator-usdhc2    ) out hi
```

So GPIO2 `PDDR` really holds `0x100` and GPIO3 `0x80`, yet the CM33 read 0. Its accesses
to the per-pin registers of non-secure pins are read-as-zero, write-ignored, while the
port-wide registers (`PCNS`, `PCNP`, `ICNS`, `LOCK`) read normally. Marking the test pin
secure settled it:

```rust
const G2: usize = 0x4381_0000;
hw_wr(G2 + 0x10, hw_rd(G2 + 0x10) & !(1 << 4)); // PCNS: pin 4 secure
hw_wr(G2 + 0x54, hw_rd(G2 + 0x54) | 1 << 4); // PDDR: pin 4 output
hw_wr(G2 + 0x44, 1 << 4); // PSOR: drive high
```

```text
HWCHK3e PCNS=0x3fffffef PDDR=0x10 PDOR=0x10 PDIR=0x0 core="cm33"
```

**Conclusion:** every RGPIO pin resets non-secure so Linux can use it. The CM33's
accesses turned out to be secure (Step 5), and RGPIO filters accesses whose security
does not match the pin. The CM33 can clear a pin's `PCNS` bit itself and then drive it.
Linux's pins were never at risk from these writes: their bits read as zero to the CM33,
and its writes to them are ignored. `PDIR` reading 0 right after `PSOR` was not chased.

## Step 5: Which Security State Each Core Runs In

Step 4 implied the i.MX 93 CM33 runs secure. The System Control Block's CPUID is readable
everywhere at `0xE000_ED00`; through the non-secure alias `0xE002_ED00` it returns the
CPU ID only from secure state.

```text
i.MX 93:   HWCHK4 SCB.CPUID=0x411fd210   HWCHK4 SCB_NS.CPUID=0x411fd210
STM32MP25: HWCHK4 SCB.CPUID=0x411fd210   HWCHK4 SCB_NS.CPUID=0x0
```

Both are Cortex-M33 r1p0. The i.MX 93 CM33 runs **secure**: nothing sets up the SAU, so
every access is secure, including through the `0x4xxx` addresses meant to be non-secure.
The MP25 M33 runs **non-secure**, as ST's reference layout says
(`Mcu.ContextProject=A35TD_TZDIS`, context `CortexM33NS`: TrustZone disabled on the
M33). The i.MX 95 M7 was not run: Armv7E-M has no security states, and the System
Manager tags its accesses non-secure (`DFMT0: sa=nonsecure`).

**Decision:** user code should run non-secure on every family. On i.MX 93 that means a
short generated secure stage at reset, then a branch to non-secure code, with secure
services (if ever needed) entered only through CMSE entry points (roadmap P6.3). Stock
TF-A grants the M33's domain its TCM and peripherals for secure access only, so its TRDC
entries have to change first. Under that model the CM33's user code and Linux are both
non-secure, so i.MX 93 GPIO isolation becomes a TRDC grant per port, as on i.MX 95, and
the `PCNS` route from Step 4 only applies to today's secure firmware.

## Step 6: Can the CM33 Change Its Own TRDC Rules

Step 5's plan needs the M33's domain (DID2) to be allowed non-secure accesses, which
stock TF-A does not grant. Reading NXP's TF-A (`imx-atf` `lf_v2.12`) suggested the CM33
could grant them itself:

- `trdc_mgr_mbc_setup` protects TRDC's own registers with global policy 7 (`0x6000`,
  secure privileged read-write) for all 16 domains, and locks only that policy.
- `trdc_try_lockup` re-applies the other policies with their lock bit, but none of the
  i.MX 93 policies set it, and the per-block words have no lock.
- `trdc_mda_set_cpu(TRDC_A, 1, 0, 0x2, …, 0x2, …, false)` makes the CM33 DID2 with
  `SA` = 2, passing its TrustZone state through to the bus.

The probe flipped and restored `NSE` for TPM1 (AIPS1 block 49, unused) in DID2's own
record, which affects only the CM33:

```rust
const W: usize = 0x4428_0458; // TRDC_A MBC0, DID2, mem0, blocks 48..55
let orig = rd(W);
wr(W, orig | 1 << 7); // TPM1 NSE
let flipped = rd(W);
wr(W, orig);
```

```text
HWCHK5 TRDC_A HWCFG0=0x21020510 MBC0.GLBCFG0=0x100080 MBC1.GLBCFG0=0xc0020 MBC1.GLBCFG1=0xc0020 core="cm33"
HWCHK5 MBC0.GLBAC0=0x6666 core="cm33"
HWCHK5 DID2 word orig=0x0 flipped=0x80 restored=0x0 core="cm33"
```

The write took and the restore put it back. The geometry matches the block arithmetic:
AIPS1 is 128 blocks of 64 KB, and each TCM is 32 blocks of 4 KB, so the secure stage and
user code can split TCM at 4 KB.

**Conclusion:** route 1 works. The generated secure stage can grant user code its
blocks without a TF-A change. TF-A rewrites `TRDC_W` and `TRDC_N` when WAKEUPMIX or
NICMIX powers back up, so grants there (GPIO2–4, AIPS2/3 peripherals, OCRAM) only hold
until a suspend; `TRDC_A` grants (TCM, MU1, LPIT1, LPUART1/2, GPIO1) are never rewritten.
