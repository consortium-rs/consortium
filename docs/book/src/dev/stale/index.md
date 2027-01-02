# Stale

These documents preserve past decisions, proposals and work estimates.
They can describe features that never shipped. For delivered changes see the
[changelog](../changelog/index.md). Hardware observations remain in the
[engineering logs](../verification/log/index.md).

The [roadmap](../roadmap/index.md) tracks work that continues beyond these designs.
The original RPI checklists predate the [configuration pipeline](../toolchain/pipeline.md).
The active plans are [TCH-A](../toolchain/tch-a-yocto-integration.md), [TCH-B](../toolchain/tch-b-configurator.md) and
[TCH-D](../toolchain/tch-d-kicad.md), [SUP-A](../support/hal/sup-a-new-drivers.md),
[COM-E](../communication/com-e-advanced-ipc.md) and [COM-E5](../communication/com-e5-zero-copy.md),
[EXP-C](../roadmap/expansion.md#exp-c-key-services-hsm) and [INT-A](../verification/int-a-warm-resets.md).

## Dated notes

| Written    | Note                                                                  |
| ---------- | --------------------------------------------------------------------- |
| 2026-04-04 | [IPC: Vision and Design](ipc-design.md)                               |
| 2026-04-04 | [TEE SDK design](tee-sdk-design.md)                                   |
| 2026-04-04 | [TEE advanced type system](tee-advanced-type-system.md)               |
| 2026-04-05 | [IPC QoS proposal](ipc-qos-design.md)                                 |
| 2026-04-06 | [RIF: Peripheral Configuration and PAC](rpi-peripheral-pac-design.md) |
| 2026-04-09 | [Architecture](architecture.md)                                       |
| 2026-04-09 | [Architecture: IPC](arch-ipc.md)                                      |
| 2026-04-09 | [Architecture: TEE](arch-tee.md)                                      |
| 2026-04-09 | [Architecture: ORT](arch-ort.md)                                      |
| 2026-04-09 | [Architecture: HMI](arch-hmi.md)                                      |
| 2026-04-09 | [Architecture: FFI](arch-ffi.md)                                      |
| 2026-04-12 | [RPI Subsystem](rpi.md)                                               |
| 2026-04-12 | [RPI Configuration](rpi-config.md)                                    |
| 2026-04-12 | [RPI Session and Pin Validation](rpi-session-and-pin-validation.md)   |
| 2026-07-19 | [PocketJS integration](pocketjs.md)                                   |
| 2026-07-22 | [On-Chip Peripheral Drivers](hal-overview.md)                         |
| 2026-11-05 | [Pin assignment](pin-assignment.md)                                   |
| 2026-12-02 | [Secure Stage and CMSE](secure-stage.md)                              |
| 2026-12-03 | [SUP-A4 Typed interrupts](sup-a4-typed-interrupts.md)                 |
| 2026-12-05 | [SUP-B1 Configuration pipeline](pipeline.md)                          |
| 2026-12-05 | [SUP-B2 i.MX 95 SCMI binding](sup-b2-imx95-binding.md)                |
| 2026-12-05 | [SUP-R Re-runs without a cold reset](sup-r-rerun-plan.md)             |
| 2026-12-07 | [SUP-C1 STM32MP2](sup-c1-stm32mp2.md)                                 |
| 2026-12-07 | [SUP-C3 i.MX 95/952](sup-c3-imx95.md)                                 |
| 2026-12-07 | [SUP-C2 i.MX 93](sup-c2-imx93.md)                                     |
| 2026-12-18 | [Restart and schema plan](restart-schema-plan.md)                     |
| 2026-12-19 | [SUP-D1 GPIO edges](sup-d1-gpio-edges.md)                             |
| 2026-12-19 | [SUP-F Configurator](sup-f-configurator.md)                           |
| 2026-12-19 | [SUP-G KiCad](sup-g-kicad.md)                                         |
| 2026-12-19 | [COM-B1 RPMsg transport and debug logging](com-b1-rpmsg.md)           |
| 2026-12-19 | [COM-C2 Formal models](com-c2-formal-models.md)                       |
| 2026-12-20 | [SUP-E1 Driver parity](sup-e1-driver-parity.md)                       |

## Design history

- [HAL Decisions](references/hal-decisions.md)
- [HAL Gap Analysis](references/embassy-gap.md)
- [Platform Management](references/platform-management.md)
