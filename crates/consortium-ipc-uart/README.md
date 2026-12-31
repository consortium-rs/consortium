# consortium-ipc-uart

Framed, full-duplex Consortium IPC over an asynchronous serial link.

Both peers use the same channel and payload MTU. A frame contains the channel,
payload and little-endian CRC32, COBS-encoded with a zero delimiter.
Damaged frames are discarded. Reception resumes at a delimiter.

Declare `[[ipc.wired]]` with `config.pattern = "uart"` and enable the MCU
runtime's `ipc-uart` feature for generated setup with optional RTS/CTS and RX DMA.

## Connect a link manually

```rust,ignore
use consortium_core::{Connect, Split};
use consortium_ipc_uart::UartTransport;

let mut link = UartTransport::new(chan, rx, tx, rx_buf, tx_buf, mtu)?;
link.connect(fingerprint).await?;
let (sender, receiver) = link.split();
```

Size the static wire buffers with `rx_buf_len(mtu)` and `tx_buf_len(mtu)`.
Keep codec scratch space separate. Give connection attempts a caller-defined
timeout if a missing peer must not block startup.

- Default `std` uses Tokio `AsyncRead` and `AsyncWrite`. Enable `unix` for raw
  8N1 serial devices and pseudo-terminal pairs.
- Disable defaults for `embedded-io-async`. Use an IRQ-buffered receiver when
  the executor may leave bytes in the hardware FIFO between polls.

[API reference](https://docs.rs/consortium-ipc-uart) · [Guide](https://book.csti.dev/content/reference/communication/index.html)

License: Apache-2.0
