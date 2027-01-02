# Expansion Layer

The expansion layer is the services an application uses on top of the platform: the TEE
shim, the HMI, and later NPU inference and key services for Cortex-M firmware ([HSM](exp-c-hsm.md)). It depends on the
contract kernel and meets other layers in composition roots. See [Architecture](../architecture.md).
See [Expansion assistance](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/expansion/assistance.md) for implementation constraints and
the [Expansion changelog](../changelog/expansion.md) for delivered changes.

## TEE

See the [Expansion reference](../../content/reference/expansion/index.md) and
[expansion assistance](https://github.com/consortium-rs/consortium/blob/main/docs/book/src/dev/expansion/assistance.md) for command signatures and slot validation.

## HMI

The first backend split is implemented: `consortium-hmi` owns the portable command
registry, `consortium-hmi-webkit` owns the Cog shell, and `consortium-hmi-pocket` hosts
PocketJS with a headless renderer and frame-boundary service delivery.
`[hmi] engine = "pocket"` is supported by `csti build` end to end (bun build, bundle/pak
staging under `dist/hmi/`, and env injection), and the optional `shell` feature hosts it
in a `winit` window. The production DRM/KMS + `libinput` shell is not implemented yet, so
`pocket` with `backend = "drm"` is rejected.

See the [Expansion reference](../../content/reference/expansion/index.md) for current usage.
