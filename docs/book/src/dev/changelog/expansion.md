# Expansion Changelog (`EXP`)

What each finished `EXP` item delivered, how it was verified and what it carried forward,
under the date it was done. The [Expansion roadmap](../roadmap/expansion.md) orders the work, and
the [project changelog](index.md) has one line per item.

Work from before the roadmap existed is in the [project changelog](index.md).

## Jan 2, 2027

### EXP-C4.1 Sealed Rust code

- **Method.** Secure Rust code is linked into one object before it joins the firmware. Its symbols are hidden except the entry
  point, and any unresolved symbol fails the step. It then uses its own `memcpy` and division.
- **Verified.** On the FRDM-IMX93, non-secure firmware called such a function 2,000 times with correct answers. Pointers into secure
  memory were refused, and IPC worked afterwards. See the [log](../verification/log/jan-2-secure-link.md#run).
- **Not in the tree.** The run used a temporary patch that enlarged the entry area. The patch and suite are archived outside the
  repository, and `csti` has no sealing step yet.
- **Carried forward.** The entry area and the move to `consortium-runtime-secure` are EXP-C4.2.
