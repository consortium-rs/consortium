# Expansion Changelog (`EXP`)

What each finished `EXP` item delivered, how it was verified and what it carried forward,
under the date it was done. The [Expansion roadmap](../roadmap/expansion.md) orders the work, and
the [project changelog](index.md) has one line per item.

Work from before the roadmap existed is in the [project changelog](index.md).

## Jan 2, 2027

### EXP-C4.5 Closing Linux's access

- **Delivered.** The i.MX 93 secure stage closes its RAM and the M33's ELE mailbox to Linux at reset. `csti` keeps that RAM out of the
  loaded image, and the secure fault record moved to `0x20001000`. The C firmware example for RPMsg closes the same access in its own stage.
- **Verified.** The `platform`, `fault` and `c-firmware` runs passed on the FRDM-IMX93, with new stages L1, L2 and F5. See the
  [log](../verification/log/jan-2-secure-link.md#closed-stage-run).
- **Breaking.** Power the board off before loading an image built with `csti` 0.9 or older.
- **Carried forward.** Linux can still read the secure code and load a different image, which is EXP-C4.4.

### EXP-C3.5 i.MX 93 UID

- **Verified.** On the FRDM-IMX93 the secure side of the M33 read the chip ID from ELE, by polling and again with the reply interrupt.
  ELE wrote to the stage's secure RAM with the access settings of NXP's boot firmware. See the
  [log](../verification/log/jan-2-secure-link.md#chip-id-run).
- **Access.** The mailbox is closed to non-secure code by default. Non-secure code got only the interrupt, for one request.
- **Not in the tree.** The run used the same temporary patch as EXP-C4.1. `uid::Reader` still uses the non-secure view, which faults on this board.
- **Carried forward.** Moving the driver behind the secure side is EXP-C4.3. The ID matches Linux's serial number. Linux can read the secure RAM, which is EXP-C4.5.

### EXP-C4.1 Sealed Rust code

- **Method.** Secure Rust code is linked into one object before it joins the firmware. Its symbols are hidden except the entry
  point, and any unresolved symbol fails the step. It then uses its own `memcpy` and division.
- **Verified.** On the FRDM-IMX93, non-secure firmware called such a function 2,000 times with correct answers. Pointers into secure
  memory were refused, and IPC worked afterwards. See the [log](../verification/log/jan-2-secure-link.md#run).
- **Not in the tree.** The run used a temporary patch that enlarged the entry area. The patch and suite are archived outside the
  repository, and `csti` has no sealing step yet.
- **Carried forward.** The entry area and the move to `consortium-runtime-secure` are EXP-C4.2.
