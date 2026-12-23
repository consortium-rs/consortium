# Expansion Layer

The expansion layer is the services an application uses on top of the platform: the TEE
shim, the HMI, and later NPU inference and Cortex-M crypto (CRY). It depends on the
contract kernel and meets other layers in composition roots. See [Architecture](../architecture.md).
Work is ordered in the [Expansion roadmap](../roadmap/expansion.md); finished items are in
the [Expansion changelog](../changelog/expansion.md).

## TEE

Design notes for `consortium-tee` and its derive macros. For current behavior, read the
[TEE introduction](../../content/introduction/tee.md) and the `consortium-tee` crate
README.

- [TEE SDK Design](tee/tee-sdk-design.md): crate structure and the CA/TA programming
  model.
- [TEE Advanced Type System](tee/tee-advanced-type-system.md): how Rust values map onto
  TEE value and memref slots.

## HMI

Consortium is moving toward a PocketJS-first HMI. PocketJS should be the primary runtime
for native embedded interfaces; the Cog/WPE WebKit backend remains a compatibility path
for applications that require browser APIs or an existing web frontend.

The first backend split is implemented: `consortium-hmi` owns the portable command
registry, `consortium-hmi-webkit` owns the Cog shell, and `consortium-hmi-pocket` hosts
PocketJS with a headless renderer and frame-boundary service delivery.
`[hmi] engine = "pocket"` is supported by `csti build` end to end (bun build, bundle/pak
staging under `dist/hmi/`, and env injection), and the optional `shell` feature hosts it
in a `winit` window. The production DRM/KMS + `libinput` shell is not implemented yet, so
`pocket` with `backend = "drm"` is rejected.

- [PocketJS Repository and Integration](hmi/pocketjs.md)

## NPU inference (planned)

[`EXP-C`](../roadmap/expansion.md#exp-c-npu-inference) puts model loading and
request handling on the Linux A-core. The SoC's NPU runs inference. A firmware
client can request a prediction through IPC without carrying a model or runtime.

## Cortex-M crypto (CRY, planned late)

[`EXP-D`](../roadmap/expansion.md#exp-d-crypto-cry) gives firmware a small
Consortium interface for operations on opaque keys. On Cortex-M33, a Secure
service checks Non-secure calls and uses assigned STM32MP2 peripherals or the
i.MX 93 EdgeLock Enclave (ELE). On i.MX 95, the M7 can use the same interface
directly if the deployed configuration and ELE firmware permit it. PSA
compatibility is optional. The BSP remains responsible for boot firmware builds.
