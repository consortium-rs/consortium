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

## Layout

The notes follow the [roadmap](roadmap/index.md)'s tracks. Support, Communication and
Expansion are three of the four layers and have a section each; the Toolchain layer's
notes are under Support (`support/cfg/`), whose track orders its work. Board
Verification and Maintenance keep the layers honest and small.

| Section                                       | Holds                                                                                         | Roadmap track |
| --------------------------------------------- | --------------------------------------------------------------------------------------------- | ------------- |
| [Architecture](architecture.md)               | The kernel, the four layers, the dependency rules and the toolchain's facts                   | all           |
| [Roadmap](roadmap/index.md)                   | The only place that orders work and records its state, with one sub-roadmap per track         | all           |
| [Changelog](changelog/index.md)               | The project-wide timeline, with one changelog per layer for what each finished item delivered | all           |
| [Support Layer](support/index.md)             | HAL, PAC and chip data, platform management, and the toolchain's configuration pipeline       | `SUP`         |
| [Communication Layer](communication/index.md) | IPC transports, the debug ring, and later RPMsg and FFI                                       | `COM`         |
| [Expansion Layer](expansion/index.md)         | TEE, HMI, and later ORT and TF-M                                                              | `EXP`         |
| [Board Verification](verification/index.md)   | Hardware-in-the-loop procedures and plans, dated engineering logs, vendor errata, new boards  | `BRD`, HIL    |
| [Maintenance](maintenance/index.md)           | The clean-out track and how these notes are kept                                              | `CLN`         |
| [Stale](stale/index.md)                       | Superseded notes, kept as history in the order they were written                              | none          |

HIL items carry `SUP` IDs (a family slice closes with its board run), but their
procedures and evidence live under Board Verification.
