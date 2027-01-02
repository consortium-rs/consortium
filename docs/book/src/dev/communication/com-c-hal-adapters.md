# COM-C2 HAL adapters

_Tracked in the [roadmap](../roadmap/communication.md#com-c-wired-links) as COM-C2, and as COM-B1 for shared memory. Design only._

Consortium's transports take any driver that implements the kernel's traits. Our own HALs implement them on their types. This
plan does the same for Embassy's HALs and `esp-hal`, so that a microcontroller outside our chip support can talk to ours:

| Transport               | Kernel interface                        | A HAL must supply                            |
| ----------------------- | --------------------------------------- | -------------------------------------------- |
| `consortium-ipc-memory` | `Doorbell` and a memory region          | A way to signal the other core and to wait   |
| `consortium-ipc-uart`   | `embedded-io-async` 0.7 `Read`, `Write` | Nothing more, if it implements these traits  |
| `consortium-ipc-can`    | `CanTx`, `CanRx`                        | Ordered transmit with back-pressure, receive |

## What the HALs have

Read from the sources of Embassy (commit `27fa68888`, 2026-12-31) and `esp-hal` 1.3.0. Nothing here has been compiled against
our transports yet.

| HAL             | Signal another core                                       | UART                                                  | CAN                                        |
| --------------- | --------------------------------------------------------- | ----------------------------------------------------- | ------------------------------------------ |
| `embassy-stm32` | HSEM on STM32H7x5 and H7x7: `blocking_notify`, `listen`   | Fits: buffered and ring-buffered halves               | Wrapper over FDCAN                         |
| `embassy-nrf`   | IPC peripheral: `trigger`, `wait`                         | Fits: buffered halves                                 | No CAN driver                              |
| `embassy-mcxa`  | None found for the second core of an MCX N94              | Fits: DMA halves                                      | Wrapper over FlexCAN                       |
| `embassy-nxp`   | None found. No i.MX RT1180 support either                 | Wrapper: the LPC55 USART has async methods, no traits | No CAN driver                              |
| `esp-hal`       | Software interrupts between the main cores. No MU or HSEM | Traits for 0.7, marked unstable                       | Wrapper over TWAI, which has async methods |

UART is almost free. Shared memory is ready to try on STM32H7 and nRF5340. An i.MX RT1180 needs a HAL and a Messaging Unit driver
first, which is work for those projects and not for an adapter.

## Decisions

1. **Adapters do not go into the transport crates.** A transport names no chip ([rule R4](../architecture.md#rules)). A HAL
   dependency inside `consortium-ipc-memory` would also force every user onto that HAL's version.
2. **One small crate per HAL, in the Support layer.** `consortium-embassy-stm32` wraps the HAL's types, because Rust does not let a
   third crate implement our traits on them directly. It depends on the kernel and that HAL, never on a transport.
3. **Each crate follows one HAL version.** These HALs make breaking releases on their own schedules. Separate crates keep one of them
   from holding back the others. The user's crate selects the chip feature.
4. **A HAL that already fits gets no crate.** UART on Embassy needs an example and a compile test only.
5. **Start as examples.** An adapter becomes a published crate once it has run on hardware and a second project wants it.
6. **The community can own them.** The interface is the kernel's public traits, so an adapter can live in any repository. We maintain
   those our own reference systems use.

## What an adapter must get right

- **Waiting takes `&self`.** `Doorbell::wait` borrows the doorbell shared, while `listen` and `wait` above need `&mut`. The adapter
  keeps one waiter per channel and rejects a second one.
- **A signal sent early must not be lost.** The HAL must keep a signal that arrives before the wait starts. HSEM and the nRF IPC
  peripheral both latch it. Run the `RacyDoorbell` cases of the memory transport against each adapter.
- **Dropping a wait is safe.** Cancel it, signal, and wait again.
- **HSEM:** unlocking notifies every core, the sender included, so each direction needs its own semaphore. `blocking_notify` spins
  until it gets the lock. Reserve those semaphores for the doorbell, and do not ring from an interrupt that can preempt a ring on the
  same semaphore. This is a doorbell only. Cross-core locking stays out of scope ([COM-H](../roadmap/communication.md#com-h-cross-core-mutual-exclusion)).
- **FDCAN:** in priority mode, `write` can drop a queued frame and return it. Our transport needs every frame, in order. The adapter
  requires FIFO mode.
- **Memory:** an adapter does not configure the MPU or cache. On a Cortex-M7 the caller must make the shared region non-cacheable.
- **ESP32:** the async I/O and CAN traits need the `unstable` feature of `esp-hal`. Only the application may enable it, not an adapter.
  `esp-hal` also reserves some of the software interrupts for itself. The main cores usually run one image and need no
  transport. Signalling the low-power core works differently on each chip and needs its own study.

## Steps

| Step | Work                                                                                            | Shows                                            |
| ---- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------ |
| 1    | Compile the UART transport against `embassy-stm32`, `embassy-nrf`, `embassy-mcxa` and `esp-hal` | The table above is right                         |
| 2    | UART between an STM32G4 and a supported board                                                   | COM-C1 grades against a peer from another HAL    |
| 3    | CAN adapter for `embassy-stm32`, in FIFO mode                                                   | The same checks over CAN FD                      |
| 4    | HSEM doorbell for `embassy-stm32`, memory transport on an STM32H745 or H747                     | COM-B1, with the first adapter for shared memory |
| 5    | nRF IPC doorbell, TWAI adapter                                                                  | On request                                       |

With [TCH-J4](../toolchain/tch-j-projects.md#j4-matched-links), generated code supplies the types and settings, and the
application passes in the adapted driver.
