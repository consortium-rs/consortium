# consortium-dbg-rpmsg

Bounded, best-effort defmt delivery on an existing Linux-hosted RPMsg bus.

The firmware runtime installs an eight-slot queue. Each slot owns one
encoded frame of at most 255 bytes. The drain uses
`consortium-ipc-rpmsg` for the endpoint handshake and calls
`ChannelTx::try_send_low_priority` on the shared outbound ring. All
low-priority endpoints share one outstanding descriptor. A full queue or busy
link drops a record. The next delivered frame reports loss.

Linux uses a dedicated rpmsg-raw endpoint and the matching firmware ELF.
Use the runtimes' `dbg-rpmsg` features for generated integration. Choose
`consortium-dbg-memory` when logs must survive a stopped controller.

[Guide](https://book.csti.dev/content/reference/communication/index.html#debug-output)

License: Apache-2.0
