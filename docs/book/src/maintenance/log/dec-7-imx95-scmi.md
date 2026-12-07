# i.MX 95, December 7, 2026 (SCMI BASE over the System Manager's MU5)

This run is B8.4, the closing step of the
[i.MX 95 System Manager binding](../dev/pmi/imx95-binding.md#b84-the-base-check) (P6.1):
the first time `consortium-pmi-scmi` talked to a real SCMI platform. The board was the
FRDM-i.MX95 (`imx95-15x15-frdm`) on its usual image, with the `mx95frdmrpmsg` System
Manager configuration and the CM7 loaded into TCM by remoteproc. Nothing on the board
changed. The build was `Consortium.scmi.toml` (`dist-scmi`), the bring-up system with the
CM7 endpoint swapped for `examples/melt-pot/imx95/mcu-scmi`. It ran with
`scripts/hil/run.sh imx95 dist-scmi`.

The firmware builds the agent from the chip database's `platform.scmi` record by hand:
`MuDoorbell` on `MU5_MUA`, request line GI0, and `Smt::with_check(…, SmtCheck::Crc32)`
over channel 0's 128-byte buffer. It then calls BASE `PROTOCOL_VERSION`,
`DISCOVER_VENDOR` and `DISCOVER_AGENT` (agent `0xFFFFFFFF`, "self") twice, once with
`Completion::Poll` and once with `Completion::Doorbell`. Finally it sends one request
whose `impCrc` has a bit flipped. It passes (`HIL S1`) if the agent reads back as `M7`,
both forms give the same answers, and the corrupted request comes back −129.

**Result:** passed on the third run. The record's values were right, the System Manager
accepted the agent's CRC32 and rejected a bad one, and both completion forms worked. The
first two runs failed on bugs in the check firmware, not in the agent or the record.

## Run 1: the canonical offset is not an address

```text
HWCHK-SCMI agent MU5_MUA GI0, SMT 0x04611000+0x80, crc32 core="cm7"
hardfault: pc=0x0000a0f0 lr=0x00003e49 cfsr=0x00008200 bfar=0x04611004 core="cm7"
```

`CFSR` `0x8200` is a precise bus fault with `BFAR` valid. `0x04611004` is the SMT
`channel_status` word, the first one the agent reads. The firmware had used the record's
`shmem` base as an M7 address, but the chip database stores peripheral windows as
canonical offsets. Each core adds its world's peripheral alias, which is
`0x4000_0000` for the non-secure M7, as `consortium-cfg` does for doorbell windows.
NXP's CM7 header puts `MU5_MUA` at `0x44610000`, so the buffer is at `0x44611000`. Fixed
in the firmware (`5ee78b2`). The convention is now in `AGENTS.md` and in the record's
schema doc.

## Run 2: identical names compared unequal

```text
HWCHK-SCMI agent MU5_MUA GI0, SMT 0x44611000+0x80, crc32 core="cm7"
HWCHK-SCMI poll BASE v2.1 vendor "NXP" agent 1 "M7" core="cm7"
HWCHK-SCMI doorbell BASE v2.1 vendor "NXP" agent 1 "M7" core="cm7"
HWCHK-SCMI crc: corrupted request rejected with CrcError core="cm7"
HIL S1 FAIL SCMI BASE over MU5: agent_is_m7=true forms_agree=false crc_rejected=true core="cm7"
```

Everything the protocol defines matched. The check compared each 16-byte name field
whole, though, and SCMI defines only the bytes up to the NUL. The System Manager leaves
the rest of the field holding whatever the buffer held before, which differed between
the passes. The check now cuts names at the terminator before comparing. If the forms
ever disagree again, it logs which field differs (`88ccf8f`).

## Run 3: pass

```text
HWCHK-SCMI agent MU5_MUA GI0, SMT 0x44611000+0x80, crc32 core="cm7"
HWCHK-SCMI poll BASE v2.1 vendor "NXP" agent 1 "M7" core="cm7"
HWCHK-SCMI doorbell BASE v2.1 vendor "NXP" agent 1 "M7" core="cm7"
HWCHK-SCMI crc: corrupted request rejected with CrcError core="cm7"
HIL S1 PASS SCMI BASE over MU5: agent M7, poll and doorbell agree, corrupted CRC rejected with -129 core="cm7"
```

What this shows:

- **The record is right for this board.** The System Manager answers on MU5 window A,
  GI0, through channel 0's buffer, and names the caller agent 1, `M7`.
  That is `SCMI_AGENT0` "M7" in `mx95frdmrpmsg.cfg`, reported as 1 because SCMI reserves
  agent 0 for the platform.
- **The CRC is the System Manager's.** Correctly checked requests were answered, and a
  one-bit change in `impCrc` was refused with `SM_ERR_CRC_ERROR` (−129), which the agent
  reports as `Status::CrcError`. The reply CRCs passed the agent's check too. So the
  local nibble-table CRC32 agrees with `CRC_Crc32` in both directions.
- **The 32-bit-only window access works.** No ECC or bus error showed up in MU5's SRAM.
- **Doorbell completion works on the M7.** The System Manager rings GI0 back on MU5_A
  (IRQ 205), and `service_interrupt::<Mu<Primary, 5>>` wakes the parked call. This is
  also the first hardware use of an i.MX 95 MU through the `bell` protocol.
- BASE is version 2.1 and the vendor is `NXP`.

## Still open

- **Clock and pin rights.** BASE needs no permissions. Whether the configuration grants
  the M7 its clocks is stage C's first SCMI run (step 11), together with the generated
  `init()` that builds the agent from the record instead of by hand.
- **i.MX 952** has no board. Its record is checked against the System Manager sources
  only.
