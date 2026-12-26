# C Linux client and Rust controller

[main.c](main.c) sends three [counter requests](../common/) through
Linux rpmsg_char. The [Rust firmware](mcu.rs) receives the first
request on connection and replies through a typed transceiver.

See the [hardware runbook](../../../../docs/book/src/dev/verification/index.md#rpmsg-board-runs) for build, staging and board checks.

For a manual exchange on a freshly booted controller, run
`dist-c-linux/app/rpmsg-counter-c /dev/rpmsgN` with the node matching
`name=rpmsg-raw`, `dst=256` and the target remoteproc under
`/sys/class/rpmsg`. The device number can change on every boot.
