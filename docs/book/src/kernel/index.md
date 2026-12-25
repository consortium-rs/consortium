# Kernel

Two processors share a message contract even when one runs Linux and the other
has no allocator. The kernel supplies the Rust types that express this contract.
Here **kernel** means Consortium's shared crates. The operating system running
on the application processor has its own kernel.

## A message crosses two boundaries

A sensor reading first becomes bytes, then travels over a link. The codec
controls the representation. The transport controls when the bytes become
available to the peer. Changing a UART link to shared memory changes the
transport while the application can keep the same message type.

| Application concern                      | Rust interface                            | Observable behavior                                                                                                                        |
| ---------------------------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| What can cross a core boundary?          | `IpcSafe` and `Schema`                    | A pointer or a platform-sized integer cannot be a portable message field. A structural fingerprint lets peers detect incompatible schemas. |
| How are bytes decoded?                   | `CodecFor<T>`                             | The decoded value can borrow the receive buffer.                                                                                           |
| When is the peer ready?                  | `Connect`                                 | The future can remain pending if the peer never starts.                                                                                    |
| Can tasks send and receive concurrently? | `Split` and `Transceiver`                 | Each task can own a half and its scratch buffer.                                                                                           |
| Can an interrupt handler try once?       | `TrySendTransport` and `TryRecvTransport` | Supported transports return `WouldBlock` without waiting or truncating a frame.                                                            |

## Choosing a codec

`postcard` is the default in a channel manifest. `consortium-core` itself
enables no codec feature by default. `prost` uses Protocol Buffers and its
message types can derive `Schema` separately. `rkyv` validates the archive
before returning a borrowed view, including on firmware without `alloc`.

A borrowed reading ties up the receiver's scratch buffer. A task that keeps a
reading across the next receive needs its own copy of the fields it retains.
The MTU bounds the encoded value, which can differ from the Rust type's size.

## Memory and notification

A region describes how bytes become visible. A doorbell signals that work may
be available. An interrupt alone does not flush a data cache. The mapping,
cache policy and layout must agree across the two endpoints. Generated links
handle these details. A manually constructed region requires a valid mapping
with no conflicting aliases for its entire lifetime.

The firmware contracts in `consortium-hal` give drivers typed peripheral
handles and interrupt bindings. [Support](../support/index.md) describes how
they relate to a board. [Communication](../communication/index.md) compares
the links, and [Generated Runtime](../content/guide/runtime.md) shows typed code.
