# Wired IPC hardware runs (COM-A3)

Run one suite at a time between an M33 and an external Linux peer. The
board's Linux application drains the debug ring and exercises shared memory
throughout. The external peer exercises the generated wired endpoint. E11
and E15 remain separate [UART](uart-runs.md) and [CAN](can-runs.md) driver
checks.

## Setup

| Board          | Family      | UART TX / RX                     | CAN TX / RX                  |
| -------------- | ----------- | -------------------------------- | ---------------------------- |
| FRDM-i.MX93    | `imx93`     | LPUART2 on UART2_TXD / UART2_RXD | CAN1 on SAI1_TXD0 / SAI1_TXC |
| STM32MP257F-DK | `stm32mp25` | USART6 on PF13 / PF14            | FDCAN1 on PB9 / PB11         |

Check the schematic and pad routing for the board revision. Remove loopback
jumpers and isolate any other driver, including a debug console on the same
pins. With power off, wire the selected link.

- **UART** uses a voltage-compatible logic-level adapter. Cross TX to RX,
  connect ground, and leave RTS and CTS disconnected. The peer sets
  115200 baud, 8N1 and no flow control. Both boards use circular RX DMA.
- **CAN** needs a transceiver between controller TX/RX and CANH/CANL.
  Connect CANH to CANH and CANL to CANL, use a common reference and check
  for one 120 Ω termination at each end. Enable the transceiver. Use an
  isolated test bus with an active SocketCAN adapter. For FD, both ends
  and the transceivers must support bit-rate switching at 2 Mbit/s.
  The M33 transmits standard ID `0x220` and accepts `0x221`.

## Build and stage

From the repository root in the Linux build environment, set `board` and
`suite` to one of the six combinations. On macOS use `just linux-full` and
the matching BSP mounted at `/root/linux`. The i.MX 93 wired MCU projects
enable size optimization and LTO even for debug builds to fit code TCM.

```sh
board=imx93                  # or stm32mp25
suite=ipc-uart               # or ipc-can or ipc-can-fd
project=examples/$board/hil/$suite
dist=dist-$board-$suite
csti build --linux /root/linux --manifest "$project/Consortium.toml" --dist "$dist"
cp "$project/Consortium.toml" "$dist/"
```

Record `git rev-parse HEAD` on the host. Use OpenSTLinux with the M33
remoteproc node for the DK. A build made with `--skip-remoteproc-check`
against a kernel missing that node cannot boot this firmware. Apply the
generated ownership grants and device tree, including DMA access for UART.
Follow the [board procedure](index.md#procedure) and start from a cold boot.
Keep Linux awake on i.MX 93. Suspend loses the shared memory windows.
Copy the staged directory and `scripts/hil/run.sh` to the board.

## Start the peer first

Copy `scripts/hil/wired.py` to the peer. Use Python 3 on Linux. For CAN,
configure a dedicated, idle interface before starting the peer. Choose one
of these commands with the interface down, then bring it up.

```sh
# Classic CAN
sudo ip link set can0 type can bitrate 500000 fd off
# OR CAN FD
sudo ip link set can0 type can bitrate 500000 dbitrate 2000000 fd on
sudo ip link set can0 up
```

Run the matching command and wait for `READY`. The peer waits up to 120 s
for the first hello and allows 15 s between checkpoints thereafter.

```sh
python3 wired.py ipc-uart /dev/ttyUSB0 >peer.log 2>&1
# OR
python3 wired.py ipc-can can0 >peer.log 2>&1
# OR
python3 wired.py ipc-can-fd can0 >peer.log 2>&1
```

Watch `tail -f peer.log` in another terminal. On the board as root, use the
matching family, suite and directory. Replace the revision with the recorded
commit. The default run lasts 40 s. The wired task starts after 3 s and
has a 30 s deadline. Restart the peer for every board run.

```sh
REVISION=your-commit-hash sh run.sh imx93 ipc-uart dist-imx93-ipc-uart
```

## Grading and evidence

Require both `RESULT: PASS` on the board and `PEER RESULT PASS` on the
peer, with zero exit codes. Missing required stages, a timeout or any
failure invalidates the run. The identifiers group checks by purpose.
The on-wire order is W5, W2, W1, W6, W3, W4, W7, W8, W9.

| Stage | Required observation                                                                                                                                                      |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| W1    | Connect accepts the expected schema. A subsequent ACK with one fingerprint bit flipped produces the exact schema mismatch.                                                |
| W2    | All 16 signed postcard commands return the matching temperature and sequence. The peer records mean round-trip time in microseconds.                                      |
| W3    | Echo 0, 1, 7, 8, 9, 63, 64, 127 and 128 bytes exactly. A 129-byte MCU send returns the MTU error.                                                                         |
| W4    | The MCU sends 256 consecutive 128-byte messages without pacing. The peer checks every byte and sequence before confirming the burst and records payload bytes per second. |
| W5    | The peer delays its first ACK by 500 ms. The MCU measures at least 400 ms before connecting.                                                                              |
| W6    | The peer discards the MCU hello and starts its own exchange. The MCU returns the peer nonce in an ACK.                                                                    |
| W7    | A UART frame with a bad CRC or a CAN transfer missing continuation 1 is discarded. The next valid marker is echoed.                                                       |
| W8    | A valid packet on UART channel 8 instead of 7, or CAN ID `0x222` instead of `0x221`, is ignored before a good marker.                                                     |
| W9    | The same transport reconnects with a fresh nonce, ignores a stale wrong-schema ACK and exchanges a final marker with peer confirmation.                                   |

Archive the staged manifest, Git revision, board and BSP revisions, wiring,
peer model and interface settings, `peer.log`, runner summary and the
`/tmp/hil-<board>-<timestamp>-<suite>.log` file containing artifact hashes.
Record results separately for each combination in the
[engineering log](log/index.md). Keep failed logs with the failed stage.
The Linux host test `cargo test -p melt-pot-shared --test wired` substitutes
pipes for the adapter and controller. Its timings describe local software only.
