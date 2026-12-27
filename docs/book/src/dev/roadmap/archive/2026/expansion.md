# Expansion (`EXP`)

> **2026 archive · 26 December.** Status and IDs below belong to the original plan.
> See the [2027 roadmap](../../index.md) for current priorities and the
> [board checklist](../../board-runs.md) for outstanding evidence.

The [TEE and HMI implementations](../../../expansion/index.md) have host tests.
CI builds the OP-TEE dependencies but does not run a CA and TA together in
QEMU. Pocket has desktop and headless rendering. The production display
backend and hardware runs remain open.

- **`EXP-A` TEE.** A shim over Apache Teaclave's `optee_utee` and `optee_teec`; OP-TEE's
  logic is not ours. _Plans:_ [TEE Subsystem](../../../expansion/index.md).
  - [ ] `EXP-A1` OP-TEE's QEMU v8 platform in CI, running a CA and a `tee_service!` TA end to
        end (horizon 1).
  - [ ] `EXP-A2` STM32MP25 (OpenSTLinux ships OP-TEE), then i.MX 93 and i.MX 95.
- **`EXP-B` HMI.** `pocket` is the primary engine, `webkit` the supported backup.
  _Plans:_ [HMI Subsystem](../../../expansion/index.md).
  - [ ] `EXP-B1` Pocket's production shell: DRM/KMS with seat and `libinput`.
  - [ ] `EXP-B2` A run on a board's display. The headless renderer is the simulator.
- **`EXP-C` NPU inference.** [Plan](#exp-c-npu-inference). Host the model
  on Linux and run inference on the STM32MP25, i.MX 93 and i.MX 95 NPUs.
  - [ ] `EXP-C1` One model and a reference result shared across targets.
  - [ ] `EXP-C2` Verify acceleration on each board with its BSP.
  - [ ] `EXP-C3` Serve predictions to firmware over IPC.
- **`EXP-D` Crypto (`CRY`).** [Late roadmap](#exp-d-crypto-cry). Use TF-M
  through PSA Crypto by default, with direct ELE access as an i.MX option.
  - [ ] [EXP-D1 Service boundary](#exp-d1-service-boundary)
  - [ ] [EXP-D2 STM32MP2](#exp-d2-stm32mp2)
  - [ ] [EXP-D3 i.MX 93](#exp-d3-imx-93)
  - [ ] [EXP-D4 i.MX 95](#exp-d4-imx-95)

The proposed QEMU run covers the A-core, OP-TEE and Linux side. No simulator models these SoCs' controller
cores with their doorbells and shared memory (Renode is worth evaluating per core), so
simulator coverage is per subsystem, not the whole SoC.

## Planned packages

The [workspace projection](simplify.md#workspace-size) assumes four new
packages. The roadmap IDs identify the work. The [architecture](../../../architecture.md)
determines which layer owns each package.

| Milestone         | Proposed package     | Layer     | Responsibility                                       |
| ----------------- | -------------------- | --------- | ---------------------------------------------------- |
| EXP-C             | `consortium-npu`     | Expansion | Linux inference service and runtime adapters         |
| EXP-D1            | `consortium-cry`     | Expansion | Common Rust types and errors for supported calls     |
| EXP-D2            | `consortium-cry-tfm` | Expansion | TF-M client using PSA Crypto across supported boards |
| EXP-D3 and EXP-D4 | `consortium-cry-ele` | Expansion | Direct NXP EdgeLock Enclave (ELE) client             |

Group clients by service API. Generated firmware selects a client for each
target. Keep platform setup in Support and client bindings in Expansion.
The NPU projection assumes runtime adapters fit in one package.

## EXP-C NPU inference

The Linux application owns the model and schedules inference on the board's
NPU. Choose the runtime per target based on measured NPU offload. Vendor
runtimes and ONNX Runtime with a suitable execution provider are candidates
behind the same application interface.

### EXP-C1 Model and reference result

Choose a small quantized classifier with fixed input dimensions. Record tensor
names, shapes, element types, layout, quantization and preprocessing alongside
the model. Run a fixed set of inputs on the host to establish expected scores
and a numerical tolerance. Reject incompatible input buffers before submission.

### EXP-C2 Board backends

Evaluate each path on an NPU-equipped part with the deployed Linux BSP. These
are candidates to verify when the work starts.

| Target    | First experiment                                                                               |
| --------- | ---------------------------------------------------------------------------------------------- |
| STM32MP25 | Compile an NPU-targeted Network Binary Graph (NBG) and load it with X-LINUX-AI's STAI MPU API. |
| i.MX 93   | Compile for Arm Ethos-U65 with Vela and test the BSP's delegate.                               |
| i.MX 95   | Prepare the model with the matching eIQ Neutron tools and test the Neutron delegate.           |

[ST's STAI MPU guide](https://wiki.st.com/stm32mpu/wiki/STAI_MPU%3A_AI_unified_API_for_STM32MPUs)
documents CPU execution for direct ONNX input and acceleration for NBG.
For both NXP targets, match the conversion tools and delegates to the BSP's
[i.MX Machine Learning User's Guide](https://www.nxp.com/docs/en/user-guide/UG10166.pdf).

Stage each target's compiled model with its source model hash, compiler version
and runtime requirements. On each board, compare predictions against `EXP-C1`
and capture a runtime profile showing which operators ran on the NPU. Record
CPU partitions, warm inference latency and peak memory. A CPU-only run is
useful for diagnosis and cannot close the board milestone.

### EXP-C3 Inference over IPC

Start with one request in flight. Send a model ID, request ID and a small
fixed-size input that fits the negotiated channel MTU. Return the request ID
with class and score or a typed error. The application wires the IPC channel
to the Linux inference service. Check that local and remote predictions agree,
reject unknown models, and report an unavailable NPU to the caller. Measure
end-to-end latency separately from inference time.

## EXP-D Crypto (CRY)

After initial HAL breadth work, let Cortex-M firmware use a key without
receiving its bytes. Use Trusted Firmware-M (TF-M) by default through its
[PSA Crypto client API](https://trustedfirmware-m.readthedocs.io/en/latest/integration_guide/services/tfm_crypto_integration_guide.html).
On i.MX, allow an explicit direct client for
[NXP's ELE HSM API](https://docs.nxp.com/bundle/RM00284/page/topics/overview.html).
Keep algorithm implementations, key storage and access enforcement with the
provider. Custom crypto drivers and a Consortium secure-call ABI are out of scope.

### EXP-D1 Service boundary

Start with one bounded signing call using a provider-specific opaque key
reference. Bind the selected SDK's client functions and preserve errors for
unsupported operations, denied keys and unavailable services. If the selected
service is unavailable, report it without switching providers. A TF-M port
that uses ELE internally still exposes PSA Crypto to the caller.

Test error mapping with host fakes. On each board, verify a signature against
the public key and demonstrate a denied operation with Linux running. Record
the SDK and firmware versions, caller permissions and required boot inputs
under [SUP-D4](support.md). Leave boot firmware builds to the BSP.

### EXP-D2 STM32MP2

Use STM32MP2 as the first TF-M integration candidate. Verify a suitable
M33 port, Secure image, matching client library and enabled PSA operations
for the chosen board. Check RIF grants against Linux and OP-TEE ownership.
The TF-M client needs no direct access to crypto peripherals.

### EXP-D3 i.MX 93

Check whether TF-M can host the required services alongside the
[existing Secure PMI stage](../../../stale/secure-stage.md) responsibilities.
Preserve the PMI ABI and verify the Secure image layout before enabling PSA.
For direct ELE, check the M33 caller's permission to use the
[RT S3MU window](https://github.com/nxp-mcuxpresso/mcux-devices-imx/blob/d0112c674564adbc10418148001d13b5541ed532/i.MX93/MIMX9352/MIMX9352_cm33_COMMON.h)
(`MU_RT__S3MUA`) and the required ELE services.

### EXP-D4 i.MX 95

Try a direct M7 client without a CMSE stage. NXP's
[EVK System Manager configuration](https://github.com/nxp-imx/imx-sm/blob/eec232878ab7dd460f5a8f3767d39dc7e9412efa/configs/mx95evk.cfg)
assigns `MU_ELE5` to the M7 (`LM1`). Check the deployed configuration before
selecting a window. The M7 caller and driver share a trust domain, so rely on
ELE-enforced key restrictions for isolation. Enable only services verified for
that domain and firmware revision.

### ELE SDK investigation for both i.MX targets

Confirm that NXP supplies callable bindings for the target core, firmware
and operation. The [Linux library](https://github.com/nxp-imx/imx-secure-enclave)
alone cannot establish bare-metal support. Verify session lifetime, MU
ownership, buffer accessibility, cache maintenance and timeout recovery.
If the SDK lacks a required call, record the gap and leave that path disabled.
