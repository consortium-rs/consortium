# Development Notes

This part of the book is for maintaining and evolving Consortium rather than learning its
public workflow. For current usage, begin with the
[User Guide](../content/guide/index.md). When a note here conflicts with the guide or with
crate source, the current source is authoritative.

## Architecture

The workspace has a **contract kernel** (`consortium-core`, `consortium-hal`,
`consortium-macros`) and four **layers** above it: Toolchain, Support, Communication and
Expansion. Layers never depend on one another; they meet only in composition roots
(generated code and the runtimes). [Architecture](architecture.md) is the normative
description: what each part owns, the dependency rules, and where the code still
departs from them.

## Implementation and evidence

- [Configuration pipeline](toolchain/pipeline.md) describes the compiler phases and emitted artifacts.
- [HAL and PAC internals](support/hal/index.md) and [platform management](support/pmi/index.md)
  describe the generated maps, driver lifetimes and hardware backends.
- [Board verification](verification/index.md) contains the procedures, engineering logs and errata.
- The [project roadmap](roadmap/index.md) tracks priorities and status across six tracks, following the [board runs](roadmap/board-runs.md).
- The [changelog](changelog/index.md) records released work. [Stale](stale/index.md) holds superseded designs and completed plans.

[SUP-D4](support/cfg/sup-d4-complete-generated-trees.md) is a separate proposal
for complete generated trees. Current builds generate fragments and a wrapper.
