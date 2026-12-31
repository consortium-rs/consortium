# i.MX 95, December 4, 2026 (PocketJS UI and OP-TEE)

The first run of an HMI on a board, and the first attempt at a trusted application. Both
used the FRDM-i.MX95 and variants of melt-pot added in
[#95](https://github.com/consortium-rs/consortium/pull/95). The suites are now
`examples/imx95/hil/hmi` and `examples/imx95/hil/tee`.

**Result:** the HMI passed `H1` to `H5` at 59 frames per second. The OP-TEE check stopped
at `T3`, because the board image refused every trusted application, NXP's own included.

**About this entry.** It was written on December 31 from the output kept in that day's
session and from #95. The full logs are lost. The copy of
`hil-imx95-20261204-091423.log` kept on the board was already empty at 09:29 UTC that day.
The excerpts below are exact, but other lines were not kept.

## Setup

- A 1024x600 HDMI panel, with Weston running. Weston exits at boot when no display is
  connected, so connect the panel first.
- The UI is laid out at 512x300 logical pixels and scales by exactly 2. It is drawn on the
  CPU.
- PocketJS 0.17. Version 0.9.0 of Consortium ships 0.18, which has not run on a board.

## HMI

| Stage | Check                                       | 09:06 | 09:14 | 09:17   |
| ----- | ------------------------------------------- | ----- | ----- | ------- |
| `H1`  | The Wayland socket is present               | PASS  | PASS  | PASS    |
| `H2`  | PocketJS loads the bundle and its pak       | PASS  | PASS  | PASS    |
| `H3`  | The UI mounts                               | PASS  | PASS  | PASS    |
| `H4`  | The UI shows a CM7 reading                  | PASS  | PASS  | MISSING |
| `H5`  | The UI runs 600 frames and readings advance | PASS  | PASS  | FAIL    |

The IPC stages `A1` to `A12` and `M1` to `M8` passed in the first two runs, except `A6`, which is
sampled and was not graded. From the 09:14 run, with `DURATION=40`:

```text
2026-12-04T09:14:24.960783Z  INFO melt_pot_imx95_app::hmi: HIL H1 PASS Wayland socket /run/user/0/wayland-0
2026-12-04T09:14:25.019510Z  INFO melt_pot_imx95_app::hmi: HIL H3 PASS UI mounted
2026-12-04T09:14:25.020357Z  INFO melt_pot_imx95_app::hmi: HIL H2 PASS loaded /opt/consortium/hmi/melt-pot-main.js (logical 512x300)
2026-12-04T09:14:25.255286Z  INFO melt_pot_imx95_app::hmi: HIL H4 PASS UI shows CM7 reading seq=0 temp_mdc=20000
2026-12-04T09:14:34.962593Z  INFO melt_pot_imx95_app::hil: HIL A13 steady: received=10 last seq=9 gaps=0 mu7 IRQs=11 ring flags=0x0
2026-12-04T09:14:35.134200Z  INFO melt_pot_imx95_app::hmi: HIL H5 PASS 600 frames in 10.1s (59.3 fps), 99 polls, UI seq=10 CA55 seq=Some(10)
2026-12-04T09:14:54.963463Z  INFO melt_pot_imx95_app::hil: HIL A13 steady: received=30 last seq=29 gaps=0 mu7 IRQs=31 ring flags=0x0
```

The first run gave 59.5 frames per second, and a photo of the panel showed the readings.

**Weston's panel stayed on screen in the first run.** Its desktop shell hides the panel
only for fullscreen windows, and the kiosk opened a normal one. `ShellConfig::fullscreen`
fixed this before the 09:14 run.

**The 09:17 run failed on a new UI bundle, which added animations:**

```text
HIL H5 FAIL the shell stopped: running PocketJS guest frame: NodeSlot jump requires the compiled model transform
```

The four animated components now take their node from a `ref` callback, as PocketJS's own
components do. The fixed bundle was then run by hand and reported as passed at 09:24, with the
animations confirmed by eye. That run was recorded on video and its log was not kept.

**Not covered.** The bundle was reformatted after the last board run and not run again.
Touch input, loss of the display and a shell without Weston were not tested. They belong to
[`EXP-B`](../../roadmap/expansion.md#exp-b-hmi).

## OP-TEE

`T1` (`/dev/tee0` and `tee-supplicant`) and `T2` (the application is installed) passed.
`T3` failed in every run, so `T4` and `T5` never ran:

```text
2026-12-04T09:34:13.230196Z ERROR melt_pot_imx95_app::tee: HIL T3 FAIL TEEC_OpenSession on 790968e4-e976-4d56-9f1c-81ed97b10645: A security fault was detected. (error code 0xffff000f, origin 0x3) (a signature the OS rejects reports as a security error)
```

The board runs OP-TEE 4.10.0.imx. Trying other applications ruled out our signing:

| Trusted application                                   | Result                |
| ----------------------------------------------------- | --------------------- |
| NXP's `os_test`, `xtest 1006`                         | `TEEC_ERROR_SECURITY` |
| The same `os_test`, signed again by our container     | `TEEC_ERROR_SECURITY` |
| NXP's `crypt`, `xtest 4001`                           | `TEEC_ERROR_SECURITY` |
| A minimal C application from OP-TEE's `ta_dev_kit.mk` | `TEEC_ERROR_SECURITY` |

Starting `tee-supplicant` with an empty `/var/lib/tee` did not help. `xtest 1001` passes, but it only reaches
a service built into OP-TEE, so it does not show that applications load.

**Cause: unknown.** OP-TEE's logging is off in this image. The `rpmsg` System Manager
configuration is a suspect, not confirmed. `T3` to `T5` need an image that loads NXP's
own applications first. This is part of
[`EXP-A2`](../../roadmap/expansion.md#exp-a-trusted-execution).
