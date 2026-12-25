# consortium-ipc-transport-memory

Bidirectional IPC over a shared memory window and a doorbell.

In generated code, connect an endpoint with
`Transceiver::connect(channels.SENSOR).await?`. Each endpoint connects
independently. The caller owns any timeout.

## Manual setup

Choose opposite roles, matching layouts and a doorbell for each direction.
The region must cover the descriptor, table and aligned slots for the life
of the link. Match cache maintenance to the mapping.

```rust,ignore
use consortium_core::{Connect, Secondary, Split};
use consortium_ipc_transport_memory::{DescriptorLayout, SharedMemoryTransport};

// SAFETY: The region covers the negotiated layout and has no conflicting aliases.
let mut link = unsafe {
    SharedMemoryTransport::<Secondary, _, _>::new(ch_tx, ch_rx, doorbell, region)
};
link.connect(DescriptorLayout::new(2, 256)).await?;
let (sender, receiver) = link.split();
```

A normal send publishes one frame. A busy slot returns `Error::NoChannel`.
For `send_acked`, configure `new_acked` on both sides with separate acknowledgement
lines. The peer must drain receives. Cancelling the wait leaves the message
published. Disable default features for `no_std` firmware.

[API reference](https://docs.rs/consortium-ipc-transport-memory) · [Guide](https://book.csti.dev/content/introduction/ipc.html)

License: Apache-2.0
