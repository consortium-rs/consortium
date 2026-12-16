# Development Notes

This part of the book is for maintaining and evolving Consortium rather than learning its
public workflow. For current usage, begin with the
[User Guide](../content/guide/index.md). When a note here conflicts with the guide or with
crate source, the current source is authoritative.

## Layout

The notes follow the [roadmap](roadmap/index.md)'s tracks. Support, Communication and
Expansion are the three **project layers**: what Consortium ships. Board Verification and
Maintenance keep those layers honest and small.

| Section                                       | Holds                                                                                                 | Roadmap track |
| --------------------------------------------- | ----------------------------------------------------------------------------------------------------- | ------------- |
| [Roadmap](roadmap/index.md)                   | The only place that orders work and records its state, with one sub-roadmap per track                 | all           |
| [Changelog](changelog/index.md)               | The project-wide timeline, with one changelog per layer for what each finished item delivered         | all           |
| [Support Layer](support/index.md)             | HAL, PAC and chip data, platform management, the configuration pipeline: designs, plans and decisions | `SUP`         |
| [Communication Layer](communication/index.md) | IPC transports, channels and codecs                                                                   | `COM`         |
| [Expansion Layer](expansion/index.md)         | TEE, HMI, and the services built on top of the other two layers                                       | `EXP`         |
| [Board Verification](verification/index.md)   | Hardware-in-the-loop procedures and plans, dated engineering logs, vendor errata, new boards          | `BRD`, HIL    |
| [Maintenance](maintenance/index.md)           | The clean-out track and how these notes are kept                                                      | `CLN`         |
| [Stale](stale/index.md)                       | Superseded notes, kept as history in the order they were written                                      | none          |

HIL items carry `SUP` IDs (a family slice closes with its board run), but their
procedures and evidence live under Board Verification.
