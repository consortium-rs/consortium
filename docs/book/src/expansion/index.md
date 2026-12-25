# Expansion

A project can add a trusted service or a graphical interface without
changing the message contract between Linux and firmware. These services
have different deployment requirements.

## Trusted commands

An OP-TEE command has four parameter slots. Primitive values use value
slots. A structured value uses a memory reference and a codec that returns
an owned value. A borrowed archive cannot outlive the shared call buffer.

The client allocates output space before invoking the trusted application.
The `TeeParam` derive reserves up to 1024 bytes by default. A
`#[tee(max_size = N)]` override changes that bound. Oversized inputs fail
before dispatch. The generated dispatcher validates unused slots as well
as the inputs and outputs.

The Linux client uses the `ca` feature. Trusted builds disable defaults
and enable `ta`. The [TEE introduction](../content/introduction/tee.md)
describes the client and service roles.

## User interfaces

Both adapters accept a `Bridge` registry. A request carries a command,
payload and ID. Dispatch returns a future. The adapter polls it and uses
the ID to associate the result with the original request.

| Engine   | Content and execution                                         | Deployment requirement                                      |
| -------- | ------------------------------------------------------------- | ----------------------------------------------------------- |
| `cog`    | Web content in WPE WebKit, with an optional debug URL         | Linux native libraries and a running GLib main loop         |
| `pocket` | PocketJS bundle and matching resource pack, CPU rasterization | Matching JS and Rust bindings and a host that drives frames |

PocketJS delivers service responses at frame boundaries. Its optional
desktop shell uses a window. Direct DRM/KMS hosting is unavailable.
Firmware can forward logical input events via `consortium_hmi::input`
without the `std` command registry.

See [HMI](../content/introduction/hmi.md) for the frontend contract.
