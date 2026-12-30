# Expansion (EXP)

## EXP-A Trusted execution

- [ ] **A1 OP-TEE in CI** _(v0.10)_ Run a Linux client and a `tee_service!` trusted application together on OP-TEE QEMU v8 in CI. Exercise a successful call and an invalid request through the [Teaclave integration](../expansion/index.md).
- [ ] **A2 OP-TEE on boards** _(v0.12)_ Repeat on STM32MP25, then i.MX 93 and 95. Record the BSP, TA deployment, client result and access failures. QEMU covers the Linux and OP-TEE path only.

## EXP-B HMI

- [ ] **B1 Production shell** _(v0.13)_ Complete the Pocket production shell with DRM/KMS, seat management and libinput. Keep headless rendering for simulation and WebKit as the alternate engine.
- [ ] **B2 Physical display** _(v0.14)_ Run the same application on a physical display. Verify input, redraw, seat loss and recovery on each qualifying board.

## Proposed packages

| ID     | Package              | Responsibility                               |
| ------ | -------------------- | -------------------------------------------- |
| EXP-C1 | `consortium-cry`     | Common Rust types and errors                 |
| EXP-C2 | `consortium-cry-tfm` | Default TF-M client using PSA Crypto         |
| EXP-C3 | `consortium-cry-ele` | Explicit direct NXP ELE client               |
| EXP-D  | `consortium-npu`     | Linux inference service and runtime adapters |

Select clients by service API in generated firmware. Keep platform setup in
Support and provider bindings in Expansion under the [architecture rules](../architecture.md).

## EXP-C Crypto (CRY)

After initial HAL breadth work, let Cortex-M firmware use a key without
receiving its bytes. Use Trusted Firmware-M (TF-M) by default through its
[PSA Crypto client API](https://trustedfirmware-m.readthedocs.io/en/latest/integration_guide/services/tfm_crypto_integration_guide.html).
On i.MX, allow an explicit direct client for
[NXP's ELE HSM API](https://docs.nxp.com/bundle/RM00284/page/topics/overview.html).
Keep algorithm implementations, key storage and access enforcement with the
provider. Custom crypto drivers and a Consortium secure-call ABI are out of scope.

### EXP-C1 Service boundary

- [ ] **C1 Service boundary** _(v0.16)_ Sign with a key the firmware cannot read, and show a denied call.

Start with one bounded signing call using a provider-specific opaque key
reference. Bind the selected SDK's client functions and preserve errors for
unsupported operations, denied keys and unavailable services. If the selected
service is unavailable, report it without switching providers. A TF-M port
that uses ELE internally still exposes PSA Crypto to the caller.

Test error mapping with host fakes. On each board, verify a signature against
the public key and demonstrate a denied operation with Linux running. Record
the SDK and firmware versions, caller permissions and required boot inputs
under [TCH-A](toolchain.md). Leave boot firmware builds to the BSP.

### EXP-C2 TF-M through PSA Crypto

- [ ] **C2 TF-M client** _(v0.17)_ Pass the C1 checks through TF-M on STM32MP2.

Use STM32MP2 as the first TF-M integration candidate. Verify a suitable
M33 port, Secure image, matching client library and enabled PSA operations
for the chosen board. Check RIF grants against Linux and OP-TEE ownership.
The TF-M client needs no direct access to crypto peripherals.

#### i.MX 93 Secure stage

Check whether TF-M can host the required services alongside the
[existing Secure PMI stage](../stale/secure-stage.md) responsibilities.
Preserve the PMI ABI and verify the Secure image layout before enabling PSA.

### EXP-C3 Full ELE support

Build `consortium-cry-ele` as the direct NXP provider for i.MX 93, 95 and 952.
The [HAL UID check](archive/2026/board-runs.md#ele-uid--sup-d21) proved one GET_INFO
exchange on the FRDM-i.MX95. It gives no assurance about access to other services.
Keep that narrow HAL API usable independently of Expansion.

- [ ] **C3.1 Inventory** _(v0.16)_ Inventory the supported NXP SDK calls, licenses, firmware versions and grants by core. Publish a capability matrix with explicit gaps.
- [ ] **C3.2 Sessions and keys** _(v0.18)_ Implement client initialization, session and key-store lifetimes, opaque key handles and cleanup after failure or restart. Identify any required NVM service and its owner.
- [ ] **C3.3 Services** _(v0.18)_ Start with EXP-C1 signing, then cover the supported key management, verification, hashing, encryption, authentication and random generation APIs. Track unavailable operations by firmware and core. Test successful and denied calls, unsupported services, stale handles, timeouts and recovery against the NXP client on each target.
- [ ] **C3.4 Concurrent use** _(v0.18)_ Verify concurrent Linux use, MU ownership and cache-safe buffer exchange. Record separate polling and interrupt evidence where supported.

#### i.MX 93

For direct ELE, check the M33 caller's permission to use the
[RT S3MU window](https://github.com/nxp-mcuxpresso/mcux-devices-imx/blob/d0112c674564adbc10418148001d13b5541ed532/i.MX93/MIMX9352/MIMX9352_cm33_COMMON.h)
(`MU_RT__S3MUA`) and the required ELE services.

- [ ] **C3.5 i.MX 93 UID** _(v0.16)_ Run the UID check on the M33 (`2026/SUP-D2.1`). Confirm the S3MU grant, the TRDC_A MBC0 memory 1 geometry and an ELE-writable buffer, write the M33 suite, then poll and repeat with the receive interrupt on IRQ 32. See the [known facts](../verification/index.md#other-imx-9-targets).

#### i.MX 95 and 952

Try a direct M7 client without a CMSE stage. NXP's
[EVK System Manager configuration](https://github.com/nxp-imx/imx-sm/blob/eec232878ab7dd460f5a8f3767d39dc7e9412efa/configs/mx95evk.cfg)
assigns `MU_ELE5` to the M7 (`LM1`). Check the deployed configuration before
selecting a window. Verify the 952 configuration separately. The M7 caller and driver share a trust domain, so rely on
ELE-enforced key restrictions for isolation. Enable only services verified for
that domain and firmware revision.

#### SDK and board acceptance

Confirm that NXP supplies callable bindings for the target core, firmware
and operation. The [Linux library](https://github.com/nxp-imx/imx-secure-enclave)
alone cannot establish bare-metal support. Verify session lifetime, MU
ownership, buffer accessibility, cache maintenance and timeout recovery.
If the SDK lacks a required call, record the gap and leave that path disabled.

## EXP-D NPU inference

The Linux application owns the model and schedules inference on the board's
NPU. Choose the runtime per target based on measured NPU offload. Vendor
runtimes and ONNX Runtime with a suitable execution provider are candidates
behind the same application interface.

### EXP-D1 Model and reference result

- [ ] **D1 Reference result** _(v0.14)_ Record the model, inputs, expected scores and tolerance from a host run.

Choose a small quantized classifier with fixed input dimensions. Record tensor
names, shapes, element types, layout, quantization and preprocessing alongside
the model. Run a fixed set of inputs on the host to establish expected scores
and a numerical tolerance. Reject incompatible input buffers before submission.

### EXP-D2 Board backends

- [ ] **D2 Board backends** _(v0.15)_ Match D1 on each board with a profile that shows which operators ran on the NPU.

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
and runtime requirements. On each board, compare predictions against `EXP-D1`
and capture a runtime profile showing which operators ran on the NPU. Record
CPU partitions, warm inference latency and peak memory. A CPU-only run is
useful for diagnosis and cannot close the board milestone.

### EXP-D3 Inference over IPC

- [ ] **D3 Inference over IPC** _(v0.16)_ Get the same prediction from firmware as from a local call.

Start with one request in flight. Send a model ID, request ID and a small
fixed-size input that fits the negotiated channel MTU. Return the request ID
with class and score or a typed error. The application wires the IPC channel
to the Linux inference service. Check that local and remote predictions agree,
reject unknown models, and report an unavailable NPU to the caller. Measure
end-to-end latency separately from inference time.

## EXP-E Audio example

- [ ] **E1 SAI stream** _(v0.15)_ After SUP-A2, stream a bounded audio workload through SAI and DMA. Measure
      underruns and latency while the Linux side issues control requests over IPC.
