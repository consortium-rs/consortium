# C and Rust over RPMsg

Linux initiates each exchange. The remote controller increments the value and
replies to the sender. Both examples use the same three requests on STM32MP2,
i.MX 93 and i.MX 95. Start with the STM32MP257F-DK.

| Example                            | Linux host        | Controller      | Hardware stage |
| ---------------------------------- | ----------------- | --------------- | -------------- |
| [C Linux](../rpmsg-c-linux/)       | C with rpmsg_char | Consortium Rust | R7             |
| [C firmware](../rpmsg-c-firmware/) | Consortium Rust   | C with OpenAMP  | R8             |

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
Unix datagram tests exercise both language directions, malformed requests
and a corrupt reply. Both board applications should print these lines and exit
successfully within 15 seconds.

```text
sequence=0 value=0 result=1
sequence=4660 value=305463295 result=305463296
sequence=65535 value=4294967295 result=0
```

## Board profiles

The example manifests select STM32MP257F-DK and remoteproc0. For another
index or family generate the Rust endpoint from the matching board profile.
Run from the repository root on the build host with a matching BSP kernel tree.

```sh
board=imx93
mode=c-linux
python3 scripts/hil/rpmsg/prepare.py "$board" "$mode" --index 0
csti build --release --linux "$KERNEL" \
  --manifest "examples/rpmsg-hil/$board/$mode/Consortium.toml" --dist "dist-$mode"
make -C examples/rpmsg-c-linux CC=aarch64-linux-gnu-gcc DIST="$PWD/dist-$mode"
```

Use `stm32mp25` (M33/IPCC1), `imx93` (M33/MU1) or `imx95` (M7/MU7).
For R8 follow the [C firmware build](../rpmsg-c-firmware/) for the DK or
either FRDM. Each port uses the same OpenAMP counter callback.

### FRDM-i.MX95

Set `board=imx95` above. The default uses NXP's
[`imx95-15x15-frdm-rpmsg.dts`](https://github.com/nxp-imx/linux-imx/blob/95410b04686fe850013838671606751bf66370a4/arch/arm64/boot/dts/freescale/imx95-15x15-frdm-rpmsg.dts)
with the `mx95frdmrpmsg` System Manager image. Keep MU7 bound to the Linux
mailbox driver for R7 and R8. The existing UIO image takes MU7 away from
remoteproc. The mainline FRDM tree lacks the M7 node.

The FRDM loader writes M7 TCM. The vector page starts at 0, code at
`0x1000` and RAM at `0x20000000`. Both C and Rust firmware use this layout.
The RPMsg rings, buffer pool and resource table stay in shared DDR.
Only select `--devkit imx95-19x19-evk` for the EVK, whose boot configuration
also permits loading code into DDR.

## Hardware runs

Follow the [board runbook](../../docs/book/src/dev/verification/index.md#rpmsg-board-runs)
before switching images. Use a Linux-owned mailbox, the board's vring and
buffer reservations and the matching generated device tree. Copy the staged
dist directory and `scripts/hil` to the board. The runner replaces the running
controller firmware and records the result under `/tmp`.
