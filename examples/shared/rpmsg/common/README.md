# C and Rust over RPMsg

Linux initiates each exchange. The remote controller increments the value and
replies to the sender. Both examples use the same three requests on STM32MP2,
i.MX 93 and i.MX 95. Start with the STM32MP257F-DK.

| Example                      | Linux host        | Controller      | Hardware stage |
| ---------------------------- | ----------------- | --------------- | -------------- |
| [C Linux](../c-linux/)       | C with rpmsg_char | Consortium Rust | R7             |
| [C firmware](../c-firmware/) | Consortium Rust   | C with OpenAMP  | R8             |

## Wire contract

The controller announces `rpmsg-raw` at address 256. The manifest marks only
the C party as `foreign`. Each datagram is exactly eight bytes with no hello,
tag, length prefix or C struct padding.

| Offset | Bytes | Meaning                                                           |
| ------ | ----- | ----------------------------------------------------------------- |
| 0      | 1     | Version 1                                                         |
| 1      | 1     | Request 0x01 or reply 0x81                                        |
| 2      | 2     | Sequence, little endian, echoed unchanged                         |
| 4      | 4     | Unsigned little-endian value, incremented modulo 2³² in the reply |

For example, `01 01 34 12 ff ff 34 12` becomes `01 81 34 12 00 00 35 12`.
[Packet](src/lib.rs) uses fixed byte arrays with Postcard to avoid integer
varints. [counter.h](counter.h) reads and writes the same bytes in C.

Run `just test communication host` with a native C compiler and Make. The
[interop tests](../../../../crates/consortium-ipc-rpmsg/tests/remote/interop.rs)
exercise both language directions, malformed requests and a corrupt reply
through the RPMsg remote endpoint and virtqueues. Unix datagrams connect
the C processes to the host fixture. Run just these tests with
`cargo test -p consortium-ipc-rpmsg --test remote interop::`.

Both board applications should print these lines and exit
successfully within 15 seconds.

```text
sequence=0 value=0 result=1
sequence=4660 value=305463295 result=305463296
sequence=65535 value=4294967295 result=0
```

See the [hardware runbook](../../../../docs/book/src/dev/verification/index.md#rpmsg-board-runs) for build, staging and board checks.
