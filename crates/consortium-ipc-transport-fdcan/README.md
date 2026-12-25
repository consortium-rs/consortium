# consortium-ipc-transport-fdcan

Segment typed messages across classic CAN or CAN FD frames.

Set up the CAN controller and bind its interrupts in the application.
Use different identifiers for each direction and reverse them at the peer.
The channel is local. Identifiers select traffic on the bus.

```rust,ignore
use consortium_core::{Connect, Split};
use consortium_ipc_transport_fdcan::FdcanTransport;

let mut link = FdcanTransport::new(chan, tx_id, rx_id, tx, rx, rx_buf, mtu)?;
link.connect(fingerprint).await?;
let (sender, receiver) = link.split();
```

Allocate `rx_buf_len(mtu)` bytes for reassembly. The transmitter stages one
frame at a time. The transport handles CAN FD padding and discards incomplete
messages on a sequence gap. The controller supplies the frame CRC.

Use `new_filtered` for hardware filtering. Software ID checks still apply.
Disable default features on `no_std` targets.

[API reference](https://docs.rs/consortium-ipc-transport-fdcan) · [Guide](https://book.csti.dev/content/introduction/ipc.html)

License: Apache-2.0
