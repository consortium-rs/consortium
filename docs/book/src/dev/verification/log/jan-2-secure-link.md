# January 2, 2027 (Linking Rust secure code into one ELF)

The linking experiment was built and inspected in the Linux container. The same day four experimental suites **passed on the
FRDM-IMX93**. One [runs a sealed Rust function](#board-suite-for-the-frdm-imx93). The second shows that
[only the secure side reaches ELE's mailbox](#ele-mailbox-suite) by default. In the third, ELE
[writes to the M33's secure RAM](#chip-id-suite) and its reply interrupt wakes non-secure code. The fourth
[closes Linux's access](#close-suite) to that RAM and to the mailbox, and survives a restart of the M33. The normal `platform` and `fault` suites then passed
with that closing [built into the real stage](#closing-in-the-real-stage), and so did the C firmware example with [its own](#c-firmware-stage).

On the i.MX 93 the secure stage is linked into the same ELF as the firmware, and its services are hand-written assembly. An
EdgeLock Enclave (ELE) client there would be Rust. Rust code calls helpers such as `memcpy` and the panic handler, and these must
not resolve to copies in non-secure memory. The question was whether Rust secure code can stay in one ELF with the firmware and
still contain everything it uses.

**Result:** yes. Link the secure code into one relocatable object first, hide its symbols, and reject it if any symbol
is unresolved. In the final ELF no secure reference pointed at non-secure memory. Without this step, seven helpers did.

## Setup

| Item        | Value                                                                                    |
| ----------- | ---------------------------------------------------------------------------------------- |
| Rust        | 1.101.0, LLVM 23.1.8, target `thumbv8m.main-none-eabihf`, `opt-level = "s"`              |
| Linkers     | `rust-lld` 23.1.8, GNU ld 2.42                                                           |
| Secure part | A `no_std` static library with one assembly entry (`SG`, `B.W`, `BXNS`) and a Rust body  |
| Normal part | A `no_std` firmware with its own panic handler and its own `memcpy` call                 |
| Memory map  | Secure code 24 KiB at `0x0FFE0000`, entries at `0x0FFE6000`, normal code at `0x0FFE8000` |

The addresses are examples, not the stage's real layout. The Rust body was chosen to need helpers: a copy of variable length, a
bounds check that can panic, a 64-bit division, and initialized and zeroed statics.

## Method

`seal.ld` gives the secure sections their own names, so the firmware's linker script can place them:

```text
SECTIONS {
  .s_text   0 : { *(.text .text.*) }
  .s_rodata 0 : { *(.rodata .rodata.*) }
  .s_data   0 : { *(.data .data.*) }
  .s_bss    0 (NOLOAD) : { *(.bss .bss.* COMMON) }
  .nsc      0 : { KEEP(*(.nsc)) }
  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.* .ARM.extab .ARM.extab.* .comment .debug*) }
}
```

```sh
rust-lld -flavor gnu -r --gc-sections -u __demo -T seal.ld libsecure.a -o secure.o
llvm-objcopy --keep-global-symbol=__demo secure.o
llvm-nm -u secure.o    # must print nothing
```

The firmware then links `secure.o` as an ordinary object.

## Results

| Case                                         | Outcome                                                                                        |
| -------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Seal with `rust-lld`                         | No unresolved symbol. `__demo` is the only global                                              |
| Seal with GNU ld                             | Same, but 3,796 bytes of read-only data instead of 365                                         |
| Sealed object in the firmware                | 296 secure branches and 60 secure relocations, none to normal memory                           |
| Entry from normal code                       | Only at `0x0FFE6000`, the `SG` instruction                                                     |
| `memcpy`                                     | Two copies: `0x0FFE0AC6` (secure) and `0x0FFE80EC` (normal)                                    |
| Seal twice                                   | Identical SHA-256. Both seals used the same build output                                       |
| Debug build                                  | Also sealed with no unresolved symbol                                                          |
| **Control:** unsealed, as is                 | Link failed: duplicate panic handler                                                           |
| **Control:** unsealed, duplicates allowed    | Linked. 11 of 27 secure relocations reached normal memory: 7 calls and 4 halves of 2 addresses |
| **Must fail:** secure code calls normal code | Rejected: `normal_world_helper` unresolved                                                     |
| **Must fail:** secure region of 4 KiB        | Link failed: overflow by 2,409 bytes                                                           |

The seven calls in the second control were `memclr`, `memcpy`, `memmove`, 64-bit division and three panic functions. The two
addresses were the secure statics, which landed in normal RAM. That ELF linked without a warning, so a build cannot rely on the
linker to notice.

The secure code took 6,505 bytes for a body of about 200 bytes. `memcpy`, `memmove` and the division take about 2.9 KB, and much of the rest
is text formatting pulled in by the panic messages. Code that cannot panic should be much smaller. This was not tried.

## Failed attempts

1. **Files under `target/`.** The container mounts its own volume there, so it could not see them. They were moved outside the
   repository and passed in with the command.
2. **`msr APSR_nzcvqg, r1`.** The assembler rejected it in this crate. The demo used `APSR_nzcvq`, which leaves the `GE` flags
   uncleared. Real entry code must clear them. The stage's assembly can, because it sets `.cpu cortex-m33`.
3. **`llvm-readelf`.** It is not shipped with the Rust tools. GNU `readelf` was used.
4. **Checking by value.** The first checker treated every secure word with a normal-memory value as a pointer and reported six. The
   disassembly showed five to be instructions and one to be string data. Relocations kept with `--emit-relocs` gave the reliable
   answer.

## Who reaches ELE on the i.MX 93

The same day, vendor sources were read to decide whether the M33's ELE calls should go through the secure stage.

| Caller       | Path                                                                                                                                                                                                                       |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Linux        | Its own [driver](https://github.com/nxp-imx/linux-imx/blob/95410b04686fe850013838671606751bf66370a4/drivers/firmware/imx/ele_common.c) sends through a mailbox. It does not call BL31 or OP-TEE                            |
| OP-TEE       | A separate "trust" mailbox at `0x47530000`, next to the "normal" one at `0x47520000` ([source](https://github.com/OP-TEE/optee_os/blob/b124438b52056f3e7af5dcf3e5e835e20d07765b/core/arch/arm/plat-imx/registers/imx93.h)) |
| TF-A BL31    | `0x47520000`, for a few requests of its own ([source](https://github.com/ARM-software/arm-trusted-firmware/blob/0889168cd421d229e8c1971ff66aea7b6320f762/plat/imx/imx9/common/ele_api.c))                                  |
| M33 firmware | `0x47540000` is the only mailbox we know of for it                                                                                                                                                                         |

NXP's [access table](https://github.com/nxp-imx/imx-atf/blob/eee33c1f0d6751c43090bb83975dc5103f56f3da/plat/imx/imx93/trdc_config.h)
marks `Sentinel_SOC_In` as secure for the M33 (domain 2) and as non-secure for the A55 (domain 3). This suggests that the M33's
mailbox is secure-only by default. The [mailbox suite](#ele-mailbox-suite) confirmed it on the board.

## Board suite for the FRDM-IMX93

**PASS.** The suite links a sealed Rust function into the real stage of the bring-up firmware and calls it from non-secure
code before the usual IPC stages.

The stage has room for exactly four entry points, so a local patch to `csti` doubled the entry area from 32 to 64 bytes. The patch was
reverted after the build. The suite, its source, the patch and the base commit are archived in
`Consortium/Test suites/2027-01-02 imx93-sealed`.

| Item                   | Value                                                                                         |
| ---------------------- | --------------------------------------------------------------------------------------------- |
| Base commit            | `425bd51d` plus the patch                                                                     |
| `cm33.elf` SHA-256     | `a1d418090e4c34c5020210c0ff51bc262046c1e77006366cc648b2fe50224a64`                            |
| `cm33.elf` MD5         | `0ccca6c023e6fc437e0d66b2be025605`                                                            |
| Sealed code            | 2,350 bytes of code, 48 of constants, 8 of state. No panic code, unlike the 6,505 bytes above |
| Stage with it          | 4,768 of 8,128 bytes used, 3,360 free                                                         |
| Secure state, stack    | 64 bytes, 4,032 bytes                                                                         |
| Entry                  | `0x0FFE1FE0`, the fifth. The four existing entries moved down by 32 bytes                     |
| Secure direct branches | 221, none leaving the secure blocks                                                           |
| `csti` stage checks    | Pass with the fifth entry                                                                     |

The function checks each pointer with `TTA`, copies the caller's data into secure memory, hashes and transforms it, and writes the
answer back. The sealing step also rejects initialized data, because the reset stage only clears state, and floating-point
instructions. Interrupts stay enabled during the call, while the stage's own services mask secure interrupts.

| Stage | Passes when                                                                               |
| ----- | ----------------------------------------------------------------------------------------- |
| Q1    | The first call returns the right answer and its counter reads 1, so the state was cleared |
| Q2    | `r1`, `r2`, `r3` and `r12` are zero after the return                                      |
| Q3    | Six bad pointers are refused, five of them into secure memory, and nothing is written     |
| Q4    | Empty, oversized and unknown requests are refused, and a 128-byte request works           |
| Q5    | 2,000 more calls return right answers with interrupts enabled                             |

The usual A and M stages must pass as well. Q2 does not read the flags or the floating-point registers.

The first build failed: `defmt` has no typed format for `u32` arrays.

### Run

Started from the archived suite with the device tree `bench-imx93-mua.dtb` (MD5 `be4e94db5e879e1d8969f5bbcfb7884e`). Q1 to Q5 and every
required A and M stage passed. A6 was absent, which the runner allows.

```text
07:47:05.301531Z HIL Q0 calling the sealed function at 0x0ffe1fe1
07:47:05.301585Z HIL Q1 PASS status 0, call 1, hash 0xe1bba3db16bd98a7
07:47:05.301648Z HIL Q2 PASS r1, r2, r3, r12 after return: [0x0, 0x0, 0x0, 0x0]
07:47:05.301716Z HIL Q3 PASS secure pointers: status [2, 2, 2, 2, 2, 2], nothing written true
07:47:05.301775Z HIL Q4 PASS limits: status [1, 1, 3, 0], full-size answer true
07:47:05.301887Z HIL Q5 PASS 2000 calls, 0 wrong, 48170 us with the check of each answer
```

The complete log is `Consortium/Hardware Logs/2027-01-imx93/hil-imx93-20270102-074703.log`. The times are when Linux read the lines, not when the M33 wrote them. Computing the Q1 hash again on the Mac gives the same value, so
the expected answer does not depend on the firmware.

**What this shows.** `remoteproc` loads an ELF with sealed Rust code in it, the stage clears the code's state, and non-secure firmware can call
it and get a correct answer. The code's own `memcpy` and 64-bit division work on the board. IPC still works afterwards.

**What it does not show.** Interrupts were enabled during Q5, but nothing recorded whether one arrived while secure code was running. About
24 µs per call includes the firmware's own check, so it is not the cost of a secure call. ELE was not involved.

## ELE mailbox suite

**PASS.** A second suite asks which M33 state can reach ELE's mailbox at `0x47540000`, and whether ELE answers there.

The reference manual settles the layout. The ELE window is 512 KiB at `0x47500000` (section 2), and TRDC_A checks it as eight blocks of
64 KiB (section 22.1.4, revision 7). The mailbox is therefore block 4. Its non-secure enable bit is bit 19 of
`MBC0_DOM2_MEM1_BLK_CFG_W0`, at `0x54280580` in the secure view.

| Stage | Passes when                                                                                                        |
| ----- | ------------------------------------------------------------------------------------------------------------------ |
| K1    | The checker reports eight blocks of 64 KiB, and the mailbox's block is closed to non-secure access                 |
| K2    | A non-secure read raises a bus fault at `0x47540000`                                                               |
| K3    | A secure read through `0x57540000` works, and the mailbox is idle                                                  |
| K4    | ELE answers a secure ping with header `0xE1010206` and status `0xD6`                                               |
| K5    | With only block 4 opened, non-secure code reads the same version register and its own ping is answered             |
| K6    | With block 4 closed again, the setting is the original one, non-secure access is refused and the secure ping works |

The ping is `0x17010106`: one word, no memory address and no key. Its format follows NXP's Linux driver. The secure entry point takes
an operation number and no address. The suite also logs whether secure code can still read the mailbox while block 4 is open. That is
not graded.

Each access runs with bus faults recorded and not taken, and is announced first. If the bus hangs, the last `HIL K0` line names the
access. A failed ping stops further use of the mailbox, because a late reply could still arrive.

It uses the same temporary patch for a fifth entry point, which was reverted. `cm33.elf` has the SHA-256
`10ab6fbab80fba4fc74d76ccf36aa5e432e1207785105a81cb88db4251b726b8`. The suite, its source and the patch are archived in
`Consortium/Test suites/2027-01-02 imx93-mailbox`.

### Mailbox run

Run with the device tree `bench-imx93-mua.dtb`, as before. K1 to K6 and every required A and M stage passed. A6 was absent, which the
runner allows. On the board the log is `hil-imx93-20270102-075636.log`.

| Measured                                | Value                                                                |
| --------------------------------------- | -------------------------------------------------------------------- |
| Window geometry                         | `0x00100008`: 8 blocks of 64 KiB                                     |
| Block settings, before, open and closed | `0x00000000`, `0x00080000`, `0x00000000`                             |
| Non-secure read, closed                 | Bus fault, `CFSR` `0x8200`, `BFAR` `0x47540000`, both times          |
| Version and parameters                  | `0x01000000` and `0x00000408`: 8 send and 4 receive registers        |
| Mailbox before the first ping           | Idle: `TCR` 0, `TSR` `0xFF`, `RCR` 0, `RSR` 0                        |
| Secure ping                             | `0xE1010206`, `0xD6`, 23 µs including the call and the fault wrapper |
| Non-secure ping, open                   | `0xE1010206`, `0xD6`                                                 |
| Secure read, open                       | Works, `0x01000000`                                                  |

**What this shows.** Non-secure firmware cannot reach the mailbox unless the secure side opens block 4. ELE serves this mailbox with the boot
image on this board, and both states get an answer once they have access.

**Opening the block does not lock the secure side out.** Both states reached the mailbox at the same time. The hardware does not
enforce one owner, so the secure runtime must keep the block closed.

**What it does not show.** A ping uses no memory and no key. Not tested: a request with a buffer, ELE's access to M33 memory, the receive
interrupt, and any key service. 23 µs says nothing about how long a signature takes.

## Chip ID suite

**PASS.** A third suite asks for ELE's chip record. It tests the two open parts of EXP-C3.5: memory that ELE can write for the
M33, and a reply by interrupt.

**The buffer is in the stage's secure RAM.** NXP's TF-A table gives ELE (domain 0) secure read and write access to the M33's TCM, and
the secure RAM is one block of it. ELE should see the M33's `0x20000000` as `0x20200000`, the system address in the reference manual.
The buffer is at `0x20200080` for ELE.

**The interrupt is only a wake-up.** The mailbox stays closed to non-secure code. For one request the secure side gives
interrupt 32 (reply arrived) to non-secure code through `NVIC_ITNS1`. The handler masks the line and wakes its task, which calls the
secure side to take the reply. The secure side then takes the line back. So no secure call has to wait for ELE.

| Stage | Passes when                                                                    |
| ----- | ------------------------------------------------------------------------------ |
| D1    | The mailbox is idle and closed to non-secure code                              |
| D2    | Non-secure code cannot enable interrupt 32 while it belongs to the secure side |
| D3    | ELE writes a valid record into secure RAM, and nothing just past its 256 bytes |
| D3I   | The handler runs exactly once for a second request, and the record is the same |
| D4    | The mailbox is idle again, and the line and the mailbox are closed             |

If ELE refuses the buffer, the suite tries again with ELE's non-secure access to that block allowed, and then a buffer in OCRAM. This
shows whether the access rights or the address are the cause. It stops after a timeout, because ELE could still write.

D3 prints the chip ID. Do not publish the log. `check-uid.sh` cannot compare it on this board: it needs 32 digits, and NXP's kernel prints only
the last and the first word of the ID on the i.MX 93.

`cm33.elf` has the SHA-256 `8de5cbc36b58918b13ec3beff070b9015e2e886b5fc5ed8864ef81b840a6cf89`. Its 127 secure branches stay in the
secure region, the buffer is 64-byte aligned, and vector 32 is the generated handler. It uses the same temporary patch, which was
reverted.

### Chip ID run

Run with `bench-imx93-mua.dtb`. D1 to D4 and every required A and M stage passed. A6 was absent, which the runner allows.

| Measured                       | Value                                                             |
| ------------------------------ | ----------------------------------------------------------------- |
| ELE's access to the secure RAM | Setting `0x0`: secure only, with rights `0x6666` (read and write) |
| Reply, polling                 | `0xE1DA0206`, `0xD6`, 1,478 µs                                    |
| Record                         | 160 bytes, chip word `0xA2009300`, life cycle word `0x03040010`   |
| Guard after the 256 bytes      | Intact                                                            |
| Second request, sending        | 5 µs in the secure call                                           |
| Second request, reply          | Interrupt 32 after 1,477 µs, one handler entry, same record       |
| Afterwards                     | Mailbox idle, line and mailbox closed                             |

**ELE can use the stage's secure RAM as it is configured today.** The checker allows ELE only secure access to that block, so ELE's own
accesses are secure. No shared page and no change to the boot firmware is needed. The two fallbacks did not run.

**A request does not need to block the firmware.** The secure side was busy for 5 µs of the 1,477 µs. The rest of the time
non-secure code was free, without any access to the mailbox.

**What it does not show.** No key service was called. NXP's table also gives Linux
(domain 3) non-secure read and write access to the M33's TCM, so the secure RAM is not hidden from Linux. The [read check](#read-check-run) confirmed it.

## Linux read check

**Linux can read both the secure code and the secure RAM.** NXP's TF-A table gives Linux (domain 3) non-secure access to all of the M33's TCM: read and write for the kernel, and
read for user space. The stage changes only the M33's own access. So Linux was expected to be able to read the secure RAM.

`tcm-read` runs on the board as root after the chip ID suite, which leaves ELE's record and 16 guard words in the secure RAM. It only
reads, through `/dev/mem`:

| Check | Memory                                | Linux address | Compared with                           |
| ----- | ------------------------------------- | ------------- | --------------------------------------- |
| T1    | The firmware's own code, as a control | `0x201E2000`  | The ELF                                 |
| T2    | The secure code                       | `0x201E0000`  | The ELF                                 |
| T3    | The secure RAM                        | `0x20200080`  | The record's header and the guard words |
| T4    | The chip ID in that record            |               | Linux's serial number                   |

It answers yes, no or unclear for the secure code and the secure RAM. "No" needs a bus error while the control works. The result covers
only user space. The kernel may have more access, and it must be able to write the secure code, since it loads the image.

Each read runs in its own process, so a refused read should end only that process. Ten cases with a file in place of the memory
passed in the Linux container, among them refused reads and a suite that did not run. `tcm-read` has the SHA-256
`0490ae7e41dc109a702480c183afc91d4a4d2263e0aec8ce19e4bb30137f4674`.

### Read check run

Run as root on the FRDM-IMX93 after the chip ID suite.

| Check           | Result                                                         |
| --------------- | -------------------------------------------------------------- |
| T1, control     | Readable, 239 of 239 words match                               |
| T2, secure code | Readable, 768 of 768 words match                               |
| T3, secure RAM  | Readable, valid record header, 16 of 16 guard words            |
| T4, chip ID     | Matches Linux's serial number, which has two of its four words |

**The secure RAM protects against the M33's own non-secure code and not against Linux.** A root program could read whatever ELE or the secure
side leaves there.

**It may be possible to close.** Linux's access to the secure RAM is one bit in a checker that the secure stage already writes. Closing it does not help
against a Linux that loads a different M33 image. The [close suite](#close-suite) tries it.

**The same table gives Linux the ELE window,** which contains the M33's mailbox. Whether Linux can use that mailbox was not tested.

## Close suite

**PASS.** This suite closes the access from the secure side, and then stops and starts the M33.

Three bits in TRDC_A are cleared, through its secure alias. Secure accesses by the same masters stay allowed:

| Access closed                                   | Register                                   | Bit |
| ----------------------------------------------- | ------------------------------------------ | --- |
| Linux (domain 3) to the secure RAM              | `MBC1_DOM3_MEM1_BLK_CFG_W0`, `0x54282780`  | 3   |
| Other bus masters (domain 10) to the secure RAM | `MBC1_DOM10_MEM1_BLK_CFG_W0`, `0x54283580` | 3   |
| Linux to the M33's ELE mailbox                  | `MBC0_DOM3_MEM1_BLK_CFG_W0`, `0x54280780`  | 19  |

Domain 10 matters because Linux programs those masters. Linux's own ELE mailbox is at `0x47520000`, in another block.

**Today's images would break this.** The secure RAM is a load segment with no contents, and Linux's loader zeroes it at every start. With the
access closed, the kernel would write to a refused block, which could crash Linux. The suite's image has this segment removed. The
stage zeroes its own data at reset, so nothing is lost. The `fault` suite also depends on the access: it reads its crash record there.

| Step | Passes when                                                                                                 |
| ---- | ----------------------------------------------------------------------------------------------------------- |
| 1    | While open, Linux reads ELE's record. Whether it can read the mailbox's version register is only recorded   |
| 2    | E1: ELE writes its record. E2: only the three bits changed. E3: ELE still works by polling and by interrupt |
| 3    | Linux can read neither the secure RAM nor the mailbox, while the firmware's own code stays readable         |
| 4    | After a stop and start, E1 to E3 and the A and M stages pass again                                          |
| 5    | Linux is still refused                                                                                      |

`close.sh` runs all steps. It stops before the restart if the access is not closed or the image would write to the secure RAM. The tool and the
script passed 19 cases with a simulated board. The secure code stays readable, since Linux must load it.

`cm33.elf` has the SHA-256 `94a7f52effccace25e736db93df70e8d1e3a2bc687ba9582052e000336a3822e`. It uses the same temporary patch,
which was reverted.

### Close run

All five steps passed on the FRDM-IMX93, with every required stage in both starts. A6 was absent, which the runner allows.

| Linux, as root                | Before closing         | After closing | After a stop and start |
| ----------------------------- | ---------------------- | ------------- | ---------------------- |
| Firmware's own code (control) | Readable               | Readable      | Readable               |
| Secure code                   | Readable               | Readable      | Readable               |
| Secure RAM                    | Readable               | Bus error     | Bus error              |
| M33's ELE mailbox             | Readable, `0x01000000` | Bus error     | Bus error              |

- **Linux could reach the M33's ELE mailbox before.** It read the version register. No request was sent from there.
- **The access stays closed through a stop and start.** The second start found all three bits already clear, before the suite cleared them again.
- **ELE is not affected.** It wrote the same record by polling and by interrupt after the closing, in both starts.
- **Linux loaded the image without a fault,** with the secure RAM removed from the load segments.

In the second run's log the time jumps by 51 s. The sensor messages before and after it are consecutive, one per second, and 15 in total for the
15 s run. So nothing stalled. Linux most likely corrected its clock after the boot.

**What it does not show.** No access by a bus master in domain 10 was tried. The kernel's own access was not tried either, but the same
bit covers it. Linux can still load another M33 image.

The logs are `close-imx93-20270102-082627.txt`, `hil-imx93-20270102-082627.log` and `hil-imx93-20270102-082645.log`.

## Closing in the real stage

**Result: PASS on the FRDM-IMX93.** The secure stage in the tree now closes both itself (EXP-C4.5), without a temporary patch:

- **At reset, before it handles any data.** The generated table has a `close` list with the three bits of the [close suite](#close-suite). It is part of
  the version hash that the firmware checks.
- **The secure RAM is no longer loaded.** `csti` takes that empty segment out of the image and refuses an image that still loads into the RAM.
- **The fault record moved** to `0x20001000` (`0x20201000` for Linux), the next block. It stays open to Linux. The firmware cannot be granted it.
- **Older images.** Nothing on the M33 can protect Linux from loading one. `run.sh` refuses them, and the
  [user guide](../../../content/reference/support/grants.md#imx-93) says to power the board off first.

The board run used the normal suites with new stages:

| Suite                       | New stages                                                                                                       |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `platform` with `RESTART=1` | L1 and L2: Linux is refused the secure RAM and the mailbox, before and after a restart. P1 to P7 must still pass |
| `fault`, straight after it  | F5: Linux is refused the secure RAM after a fault. F1 to F4 must find the record at its new address              |

Running `fault` second also loads another image while the access is closed.

Checked without a board: the toolchain, composition, CMSE and i.MX 93 HAL tests, Clippy, and the program headers and tables of both images. `cm33.elf` has the SHA-256
`4a61610dcaee8013204d8f0a24d4b461f6b84a55494e64511e5488f83cc1ac97` (`platform`) and
`fa35a601ffc5a0b6490a4c3bb6714a8800125e2a6b4d99bcb86c6da16efc5b80` (`fault`).

### Closed stage run

| Suite                       | Log                             | Result                                       |
| --------------------------- | ------------------------------- | -------------------------------------------- |
| `platform` with `RESTART=1` | `hil-imx93-20270102-084540.log` | PASS: the handshake, P1 to P7, R1, L1 and L2 |
| `fault`                     | `hil-imx93-20270102-084833.log` | PASS: F1 to F5                               |

- **Linux is refused.** Reads of the secure RAM and the mailbox ended in a bus error before and after the restart. The secure RAM was still refused
  after the fault.
- **Loading while closed works.** The restart loaded the same image again, and `fault` then loaded another one. Linux reported no error.
- **The fault record is readable at its new address:** magic `5ec0fa17`, SFSR `00000048`, SFAR `30000000`, EXC_RETURN `ffffffb9`, MSP_NS `2000e4a8`.
- **Both ran in one boot.** The kernel had been up for 47 s when the first run restarted the M33 and for 142 s when `fault` started. The log names are
  further apart than that, because Linux's clock was corrected in between, as in the [close suite](#close-suite).

The `fault` image's printed hash matches the one above.

### C firmware stage

**Result: PASS on the FRDM-IMX93.** The [C firmware example](https://github.com/consortium-rs/consortium/tree/main/examples/shared/rpmsg/c-firmware) has its own
secure stage. It now closes the same three settings at reset and writes its fault record to the same new address. Its image never loaded into the secure RAM.

- **Emulated.** `smoke.py` starts with everything open and requires the three bits, and only those, to be cleared. It also starts the firmware with a bad vector
  table and checks where the fault record goes. Undoing any of the four changes makes it fail.
- **Runner.** RPMsg runs skipped the check that refuses older images, because `run.sh` hands them over before it. They check now.
- **Board run.** `c-firmware` with `RESTART=1`, factory tree, `hil-imx93-20270102-090022.log`, `exit=0`. R8 and L1 passed, then R8 and L2 after a restart.
  This run causes no fault, so the record's new address is checked only in the emulator. `cm33.elf` has the SHA-256
  `bd14d7cae8e52412f0339fcae91c3e9ebb3bead68fbfbd87df7eacaf2cc928fc`.

## Archive

The code stays outside the repository. The suites need the temporary patch, and `examples/imx93` builds every folder under `hil/` as
part of its workspace. Under `Consortium/Test suites`:

| Folder                            | Content                                                              |
| --------------------------------- | -------------------------------------------------------------------- |
| `2027-01-02 secure-link`          | The linking experiment                                               |
| `2027-01-02 imx93-sealed`         | Board files, source, patch, lock file and rebuild steps              |
| `2027-01-02 imx93-mailbox`        | The same for the mailbox suite                                       |
| `2027-01-02 imx93-ele-info`       | The same for the chip ID suite                                       |
| `2027-01-02 imx93-tcm-read`       | The Linux read check, its source and tests                           |
| `2027-01-02 imx93-close`          | The close suite, its board script and tests                          |
| `2027-01-02 imx93-closed-stage`   | The `platform` and `fault` suites with the closing in the real stage |
| `2027-01-02 imx93-closed-c-stage` | The `c-firmware` run with the closing in its own stage               |

The sealed and mailbox suites were restored from the archive onto `425bd51d` and built again. Each `cm33.elf` matched the one that ran on the board, bit
for bit.

## Still open

- Show an interrupt arriving during a secure call.
- Copy initialized secure statics at reset. The suite avoids them, and the stage clears the rest.
- Clear the floating-point registers on return if secure code ever uses them.
- Choose a size for the entry area that does not need a patch for each new entry.
- Show that a bus master in domain 10 is refused. Only its setting was checked.
