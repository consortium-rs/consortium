# Expansion Layer

The expansion layer is the services an application uses on top of the platform: the TEE
shim, the HMI, and later ORT, TF-M-style secure firmware (`EXP-D`, "CMSE secure
firmware") and boot integration. Like every layer, it depends only on the contract kernel
and meets the others in composition roots; see [Architecture](../architecture.md).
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
