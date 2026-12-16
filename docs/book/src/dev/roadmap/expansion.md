# Expansion (`EXP`)

- **`EXP-A` TEE.** A shim over Apache Teaclave's `optee_utee` and `optee_teec`; OP-TEE's
  logic is not ours. _Plans:_ [TEE Subsystem](../expansion/index.md).
  - `EXP-A1` OP-TEE's QEMU v8 platform in CI, running a CA and a `tee_service!` TA end to
    end (horizon 1).
  - `EXP-A2` STM32MP25 (OpenSTLinux ships OP-TEE), then i.MX 93 and i.MX 95.
- **`EXP-B` HMI.** `pocket` is the primary engine, `webkit` the supported backup.
  _Plans:_ [HMI Subsystem](../expansion/index.md).
  - `EXP-B1` Pocket's production shell: DRM/KMS with seat and `libinput`.
  - `EXP-B2` A run on a board's display. The headless renderer is the simulator.
- **`EXP-C` ORT** _(prospective)._ A stub. Design first: CPU inference on the A-core or the
  NPUs on MP25, i.MX 93 and i.MX 95, and inference as a service another core calls.
  _Notes:_ [ORT](../stale/arch-ort.md).
- **`EXP-D` CMSE secure firmware.** Extend the generated secure stage of `SUP-C2` into an
  SDK for Rust secure services first; TF-M interop later, by demand. The veneers stay
  hand-written assembly while the CMSE ABIs are unstable in Rust.
- **`EXP-E` Boot integration.** `SUP-D4` generates complete boot-firmware inputs; this
  builds them with `meta-consortium` layers that rebuild TF-A, OP-TEE and the System
  Manager from `dist/`.

QEMU covers the A-core, OP-TEE and Linux side. No simulator models these SoCs' controller
cores with their doorbells and shared memory (Renode is worth evaluating per core), so
simulator coverage is per subsystem, not the whole SoC.
