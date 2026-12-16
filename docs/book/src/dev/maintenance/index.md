# Maintenance

Maintenance keeps the workspace and these notes small enough to change. Its roadmap track
is [Simplify (`CLN`)](../roadmap/simplify.md), and what each finished item changed is in
the [Maintenance changelog](../changelog/maintenance.md). The release runbook is
`docs/PUBLISHING.md`, outside the book.

## Keeping these notes

- **One place orders work.** Only the [roadmap](../roadmap/index.md) and its sub-roadmaps
  say what comes next and record each item's state. Plans describe how, not when.
- **Done is a dated marker.** A finished item is marked `Done (YYYY-MM-DD)` in its
  sub-roadmap and in its plan, and nothing else there. What it delivered, how it was
  verified and what moved to a later item go into its layer's changelog under that date,
  with one line in the [project changelog](../changelog/index.md).
- **Each note lives in its layer.** Support, Communication and Expansion notes go in their
  layer's section; hardware procedures, engineering logs and vendor errata go under
  [Board Verification](../verification/index.md).
- **Superseded notes go to [Stale](../stale/index.md).** A note that describes a design
  the code no longer follows moves there, in the order it was written, with a banner
  naming what replaced it. It is not edited further.
