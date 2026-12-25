# Expansion (`EXP`)

The [TEE and HMI implementations](../expansion/index.md) have host tests.
CI builds the OP-TEE dependencies but does not run a CA and TA together in
QEMU. Pocket has desktop and headless rendering. The production display
backend and hardware runs remain open.

- **`EXP-A` TEE.** A shim over Apache Teaclave's `optee_utee` and `optee_teec`; OP-TEE's
  logic is not ours. _Plans:_ [TEE Subsystem](../expansion/index.md).
  - [ ] `EXP-A1` OP-TEE's QEMU v8 platform in CI, running a CA and a `tee_service!` TA end to
        end (horizon 1).
  - [ ] `EXP-A2` STM32MP25 (OpenSTLinux ships OP-TEE), then i.MX 93 and i.MX 95.
- **`EXP-B` HMI.** `pocket` is the primary engine, `webkit` the supported backup.
  _Plans:_ [HMI Subsystem](../expansion/index.md).
  - [ ] `EXP-B1` Pocket's production shell: DRM/KMS with seat and `libinput`.
  - [ ] `EXP-B2` A run on a board's display. The headless renderer is the simulator.
- **`EXP-C` NPU inference.** [Plan](#exp-c-npu-inference). Host the model
  on Linux and run inference on the STM32MP25, i.MX 93 and i.MX 95 NPUs.
  - [ ] `EXP-C1` One model and a reference result shared across targets.
  - [ ] `EXP-C2` Verify acceleration on each board with its BSP.
  - [ ] `EXP-C3` Serve predictions to firmware over IPC.
- **`EXP-D` Crypto (`CRY`).** [Late roadmap](#exp-d-crypto-cry). A small Cortex-M
  crypto service with a Consortium call interface and hardware-specific backends.
  - [ ] [EXP-D1 Service boundary](#exp-d1-service-boundary)
  - [ ] [EXP-D2 STM32MP2](#exp-d2-stm32mp2)
  - [ ] [EXP-D3 i.MX 93](#exp-d3-imx-93)
  - [ ] [EXP-D4 i.MX 95](#exp-d4-imx-95)

The proposed QEMU run covers the A-core, OP-TEE and Linux side. No simulator models these SoCs' controller
cores with their doorbells and shared memory (Renode is worth evaluating per core), so
simulator coverage is per subsystem, not the whole SoC.

## Planned packages

The [workspace projection](simplify.md#workspace-size) assumes four new
packages. The roadmap IDs identify the work. The [architecture](../architecture.md)
determines which layer owns each package.

| Milestone         | Proposed package          | Layer     | Responsibility                                                           |
| ----------------- | ------------------------- | --------- | ------------------------------------------------------------------------ |
| EXP-C             | `consortium-npu`          | Expansion | Linux inference service, model selection and runtime adapters            |
| EXP-D1            | `consortium-cry`          | Expansion | Chip-independent call interface, service policy and errors               |
| EXP-D2            | `consortium-cry-stm32mp2` | Support   | STM32MP2 hardware access for the secure M33 service                      |
| EXP-D3 and EXP-D4 | `consortium-cry-imx9`     | Support   | ELE access for the i.MX 93 secure M33 and the i.MX 95 M7 where permitted |

Keep the provider traits shared by Expansion and Support in the existing
contract kernel. Generated firmware connects the selected provider to
`consortium-cry`. Neither layer needs a dependency on the other.
The two i.MX targets share a package while retaining their distinct access
policies. The NPU projection assumes runtime adapters fit in one package.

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

This track owns further CMSE work on STM32MP2 and i.MX 93. The [original secure stage design](../stale/secure-stage.md) records the SUP-C2 implementation.

**Late, after the initial HAL breadth work.** The first goal is for Cortex-M
firmware to use a key without giving the caller its bytes. Keep TLS and other
protocol stacks on the A-core. Boot integration here covers only the secure image,
resource assignments and firmware inputs that CRY needs. Build on the
[`SUP-D4` hand-off](support.md) and leave general boot firmware builds to the BSP.

### EXP-D1 Service boundary

Define a small, versioned Consortium interface for operations such as filling a
random buffer or signing with an opaque key handle. Start with one bounded,
single-call operation per backend. Report unsupported operations explicitly.
PSA Crypto can be a compatibility adapter if a client needs it. Neither the
caller nor the secure service needs a PSA runtime for the initial design.

On Cortex-M33, Non-secure firmware calls a Non-secure Callable (NSC) veneer.
Secure code validates the operation, key permissions and buffer ranges, copies
inputs into bounded Secure storage and returns only the allowed result. Keep
raw peripheral access and arbitrary ELE commands out of this interface.

Reuse the gateway work from `SUP-C2`. Once PMI and CRY share it, move the
veneer mechanism into the kernel per [architecture rule R2](../architecture.md).
Keep the PMI ABI independent. Expansion owns the CRY interface and service
policy, Support owns chip drivers, and generated firmware wires them together.
Test malformed calls, denied handles and backend errors with a fake provider
before running each board with its actual boot configuration.

### EXP-D2 STM32MP2

Plan the Secure M33 image and NSC region for the chosen board. Check the exact
part, boot chain, RIF grants and existing Linux and OP-TEE owners against
[ST's assignment tables](https://wiki.st.com/stm32mpu/wiki/CRYP_internal_peripheral).
For instances assigned to the M33, add PAC coverage and HAL drivers under
[`SUP-E2`](../support/hal/sup-e2-peripherals.md). Start with RNG, then consider
HASH and CRYP where available. Prefer Secure ownership, including interrupts
and any DMA buffers. Leave blocks reserved by the BSP alone.

### EXP-D3 i.MX 93

Extend the generated M33 Secure stage alongside the existing clock and pad
services. Investigate the [RT S3MU window](https://github.com/nxp-mcuxpresso/mcux-devices-imx/blob/d0112c674564adbc10418148001d13b5541ed532/i.MX93/MIMX9352/MIMX9352_cm33_COMMON.h)
(`MU_RT__S3MUA`). Verify that the board can reserve it for Secure use and deny
direct Non-secure access. The Secure service translates approved CRY requests
into EdgeLock Enclave (ELE) commands and checks the replies.

### EXP-D4 i.MX 95

Try a direct M7 client without a CMSE stage. NXP's
[EVK System Manager configuration](https://github.com/nxp-imx/imx-sm/blob/eec232878ab7dd460f5a8f3767d39dc7e9412efa/configs/mx95evk.cfg)
assigns `MU_ELE5` to the M7 (`LM1`). Check the deployed configuration before
selecting a window. The M7 caller and driver share a trust domain, so rely on
ELE-enforced key restrictions for isolation. Enable only services verified for
that domain and firmware revision.

### ELE SDK investigation for both i.MX targets

- When this work starts, pin [NXP's imx-secure-enclave](https://github.com/nxp-imx/imx-secure-enclave)
  as a reference submodule under `submodules/imx-secure-enclave`. Its Linux
  userspace library covers both chips. Compare command layouts, status handling
  and session lifetimes against the target firmware documentation. Verify
  bare-metal SDK coverage separately before choosing a Rust driver or SDK binding.
- Consortium controls the caller ABI. ELE firmware defines the MU command
  protocol. [AN14861](https://www.nxp.com/docs/en/application-note/AN14861.pdf)
  illustrates this split on RT1180. Confirm the supported commands on each i.MX
  target independently.
- On each board, verify firmware readiness, MU ownership, accessible buffer
  memory and cache maintenance. Demonstrate a permitted operation and a denied
  request while the A-core is running. Check timeout recovery before adding
  persistent keys, which may also need an NVM service.
