/**
 * Everything the landing page says lives here, plus the code samples in
 * `src/snippets/`. Edit this file, run `vp dev`, and the page re-renders.
 *
 * Keep claims in step with the sources they come from:
 * - board results and timings: `docs/book/src/dev/verification/log/`
 * - releases: `docs/book/src/dev/roadmap/index.md`
 * - layers and crates: `docs/book/src/dev/architecture.md`
 *
 * Rich-text fields accept `inline code` in backticks.
 */

import type { Site } from './types.ts'

const github = 'https://github.com/consortium-rs/consortium'
const docs = 'https://book.csti.dev'
const evaluation = `${docs}/dev/verification/log/dec-30-hardware-evaluation.html`

export const site: Site = {
  meta: {
    title: 'Consortium: one manifest for Linux and firmware',
    description:
      'A Rust framework for chips that pair Linux cores with a Cortex-M. Declare pins, clocks, memory and channels once; csti checks them and generates both sides.',
    url: 'https://csti.dev',
  },

  links: { github, docs },

  nav: [
    { label: 'Manifest', href: '#manifest' },
    { label: 'Transports', href: '#transports' },
    { label: 'Boards', href: '#boards' },
    { label: 'Architecture', href: '#architecture' },
    { label: 'Roadmap', href: '#roadmap' },
    { label: 'Docs', href: docs },
  ],

  hero: {
    title: 'One manifest for Linux and firmware',
    lede: 'Consortium is a Rust framework for chips that pair Linux cores with a real-time Cortex-M, such as STM32MP2 and i.MX 9. You declare who owns each pin, clock, memory window and channel. `csti` checks it against the chip and generates the setup code for both sides.',
    install: 'cargo install csti',
    primary: { label: 'Get started', href: `${docs}/content/guide/getting-started.html` },
    status: { label: 'v0.9.0', href: `${docs}/dev/changelog/index.html#v090` },
    statusNote: 'Early-stage. APIs still change between releases.',
    figure: {
      ballMap: 'STM32MP25xxAK',
      coordinates: 'VFBGA424-14x14',
      bodyUm: 14_000,
      groups: [
        {
          side: 'firmware',
          label: 'SPI1 on the Cortex-M33',
          pads: { PD1: 'SPI1 MISO', PD9: 'SPI1 MOSI', PD11: 'SPI1 SCK' },
          edge: 'top',
        },
        {
          side: 'linux',
          label: 'I2C1 on Linux',
          pads: { PA2: 'I2C1 SDA', PA3: 'I2C1 SCL' },
          edge: 'bottom',
        },
      ],
      alt: 'Ball map of the STM32MP257 in its 424-ball package. Three balls at the top edge carry SPI1 for the Cortex-M33 and two at the bottom edge carry I2C1 for Linux.',
      caption: 'STM32MP257, 424 balls, with the pins the manifest below assigns',
    },
  },

  manifest: {
    id: 'manifest',
    title: 'Describe the system once',
    lede: 'This is the core of the example for the STM32MP257F-DK board. Linux gets I2C1, the Cortex-M33 gets SPI1, and they share one channel in SRAM2.',
    code: { title: 'Consortium.toml', snippet: 'manifest.toml', lang: 'toml' },
    outputsTitle: 'What `csti build` writes from it',
    outputs: [
      {
        name: 'init()',
        desc: 'For each side: typed `Peripherals` and `Channels`. The firmware’s also claims clocks, sets pins and installs interrupt vectors.',
      },
      {
        name: 'memory.x',
        desc: 'The firmware linker map, matching the memory reserved from Linux.',
      },
      {
        name: 'consortium.dtsi',
        desc: 'Device-tree changes for Linux: reserved memory, doorbells, remoteproc, and the peripherals it must leave alone.',
      },
      {
        name: 'platform/',
        desc: 'Access-control settings to merge into the board’s boot firmware, for OP-TEE on STM32MP2 or the System Manager on i.MX 95.',
      },
      {
        name: 'dist/',
        desc: 'The Linux application, firmware and systemd unit, staged for a Yocto image.',
      },
    ],
  },

  check: {
    id: 'check',
    title: 'Find mistakes before the board does',
    lede: '`csti check` knows each chip’s pads, doorbells, clocks and memory. Pick a mistake to see what it says about the manifest above.',
    mistakes: [
      { label: 'A pin on the wrong pad', snippet: 'check-pad.txt' },
      { label: 'Two cores on one doorbell line', snippet: 'check-doorbell.txt' },
      { label: 'A misaligned memory window', snippet: 'check-memory.txt' },
    ],
    footnote:
      'Add `--emit resources`, `clocks` or `pinout` to see who owns what. `csti eda check` compares a KiCad netlist with the same manifest.',
  },

  code: {
    id: 'code',
    title: 'Send a Rust type between cores',
    lede: 'Both programs use the same struct and the same async channel API. `IpcSafe` rejects pointers, references and `usize`, which mean something different on the other core.',
    shared: { title: 'shared/ipc.rs', snippet: 'shared-ipc.rs', lang: 'rust' },
    sides: [
      {
        title: 'mcu/src/main.rs',
        snippet: 'mcu-main.rs',
        lang: 'rust',
        side: 'firmware',
      },
      { title: 'app/src/main.rs', snippet: 'app-main.rs', lang: 'rust', side: 'linux' },
    ],
    log: { title: 'Linux console', snippet: 'host.log', lang: 'log' },
    logNote:
      'Firmware `defmt` logs arrive in the Linux log, over shared memory or RPMsg. This is from a run on the board.',
  },

  transports: {
    id: 'transports',
    title: 'Four ways to carry a message',
    lede: 'The manifest picks the transport. Your message types and channel code stay the same.',
    items: [
      {
        name: 'Shared memory',
        crate: 'consortium-ipc-memory',
        how: 'One checked slot per direction. `config.ack` adds acknowledged sends.',
        wake: 'IPCC, MU, HSEM or GPIO',
        size: 'You choose',
        tested: 'Passed on three boards',
        onHardware: true,
      },
      {
        name: 'RPMsg',
        crate: 'consortium-ipc-rpmsg',
        how: 'Linux’s own virtio queues. Also talks to C programs and OpenAMP firmware.',
        wake: 'IPCC or MU',
        size: '495 bytes',
        tested: 'Passed on three boards',
        onHardware: true,
      },
      {
        name: 'UART',
        crate: 'consortium-ipc-uart',
        how: 'COBS frames with a CRC-32, so reception recovers after a damaged frame.',
        wake: 'Byte arrival',
        size: 'You choose',
        tested: 'Host tests only',
        onHardware: false,
      },
      {
        name: 'CAN and CAN FD',
        crate: 'consortium-ipc-can',
        how: 'Splits each message across frames and drops it if one goes missing.',
        wake: 'Frame arrival',
        size: 'You choose',
        tested: 'Host tests only',
        onHardware: false,
      },
    ],
    footnote:
      'UART and CAN links reach a controller on another board. Their drivers pass loopback on hardware, but a run between two boards is planned for v0.14.',
  },

  boards: {
    id: 'boards',
    title: 'Tested on real boards',
    lede: 'Results from December 2026. Each RPMsg run lasted ten minutes, then restarted the application ten times and the firmware ten times.',
    columns: ['STM32MP257F-DK', 'FRDM-i.MX93', 'FRDM-i.MX95'],
    checks: [
      { name: 'Clocks, pins and ownership', results: ['pass', 'pass', 'pass'] },
      { name: 'Shared-memory channel, 10 minutes', results: ['pass', 'pass', 'pass'] },
      { name: 'RPMsg channel, 20 restarts', results: ['pass', 'pass', 'pass'] },
      { name: 'RPMsg with C and OpenAMP peers', results: ['pass', 'pass', 'pass'] },
      { name: 'Firmware logs and panic text on Linux', results: ['pass', 'pass', 'pass'] },
      { name: 'UART and timer drivers', results: ['pass', 'pass', 'no-suite'] },
      { name: 'CAN controller loopback', results: ['pass', 'pass', 'no-suite'] },
      { name: 'SPI and I²C drivers', results: ['pass', 'no-suite', 'no-suite'] },
      { name: 'DMA scatter-gather', results: ['not-run', 'pass', 'no-suite'] },
      { name: 'OP-TEE application, HMI on a display', results: ['not-run', 'not-run', 'not-run'] },
    ],
    footnote:
      'The i.MX 93 UART and timer checks ran before v0.9.0 changed its mailbox side and have not been repeated.',
    latency: {
      title: 'Memory placement decides the latency',
      lede: 'Mean round trip of a 495-byte message between Linux and firmware over shared memory.',
      rows: [
        { board: 'STM32MP257F-DK', placement: 'firmware in DDR', us: 944, onChip: false },
        { board: 'STM32MP257F-DK', placement: 'firmware in SRAM2', us: 68, onChip: true },
        { board: 'FRDM-i.MX95', placement: 'channel in DDR', us: 105, onChip: false },
        { board: 'FRDM-i.MX95', placement: 'channel in TCM', us: 36, onChip: true },
      ],
      footnote:
        'Short bench runs. The two boards use different test programs, so compare within a board.',
    },
    chips: {
      title: 'Chip support',
      lede: 'A result counts only for the chip it ran on.',
      items: [
        {
          name: 'STM32MP25',
          firmwareCore: 'Cortex-M33',
          status: 'Runs on hardware',
          tested: true,
        },
        { name: 'i.MX 93', firmwareCore: 'Cortex-M33', status: 'Runs on hardware', tested: true },
        { name: 'i.MX 95', firmwareCore: 'Cortex-M7', status: 'Runs on hardware', tested: true },
        {
          name: 'STM32MP23, STM32MP21',
          firmwareCore: 'Cortex-M33',
          status: 'Host tests only',
          tested: false,
        },
        {
          name: 'i.MX 952',
          firmwareCore: 'Cortex-M7',
          status: 'Host tests only',
          tested: false,
        },
        { name: 'i.MX 937', firmwareCore: 'Cortex-M7', status: 'Planned for v0.12', tested: false },
        {
          name: 'i.MX 93W, i.MX 94',
          firmwareCore: 'Cortex-M33, Cortex-M7',
          status: 'Planned, no date',
          tested: false,
        },
      ],
    },
    evidence: { label: 'Read the full board log', href: evaluation },
  },

  faults: {
    id: 'faults',
    title: 'Built for the day one side stops',
    lede: 'Linux and firmware boot, crash and update separately. The channel between them has to notice.',
    items: [
      {
        title: 'Either side can restart',
        desc: 'The other side gets `PeerRestarted` and calls `reconnect`. Restarting the firmware through remoteproc needs no reboot.',
      },
      {
        title: 'Mismatched builds are refused',
        desc: 'Both sides compare a fingerprint of the message types when they connect, so an old firmware cannot misread a new application.',
      },
      {
        title: 'A panic reaches Linux',
        desc: 'The firmware’s last message is sent to the Linux log with its file and line. Delivery is best effort, and it arrived on all three boards.',
      },
    ],
    checkersTitle: 'The shared-memory protocol is also model-checked in CI',
    checkers: [
      { tool: 'TLA+', checks: 'Handshake, slots and waiting. Found a reconnect that could stall.' },
      { tool: 'herd7', checks: 'AArch64 memory ordering. Found a missing acquire.' },
      { tool: 'loom', checks: 'Wake-ups and cancellation in the Rust wait code.' },
      { tool: 'Kani', checks: 'Bounds in UART, CAN and slot framing.' },
      { tool: 'Stateright', checks: 'The shipped handshake code, with up to two restarts.' },
    ],
    more: { label: 'How the formal checks work', href: `${docs}/dev/communication/formal.html` },
  },

  architecture: {
    id: 'architecture',
    title: 'Four layers that meet only in your program',
    lede: 'No layer depends on another. They share a small kernel of contracts, so you can use a driver without the transport, or the transport without the drivers.',
    roots: {
      name: 'Your program',
      desc: 'Application and firmware crates, the generated `init()`, and the two runtimes.',
      crates: ['consortium-runtime-app', 'consortium-runtime-mcu'],
      href: `${docs}/composition/index.html`,
    },
    layers: [
      {
        name: 'Toolchain',
        desc: 'Reads the manifest and generates code. Never runs on the target.',
        crates: ['csti', 'consortium-builder', 'consortium-cfg', 'consortium-data'],
        href: `${docs}/toolchain/index.html`,
      },
      {
        name: 'Support',
        desc: 'Drivers, registers and platform management for each chip.',
        crates: [
          'consortium-hal-stm32mp2',
          'consortium-hal-imx9',
          'consortium-pac-stm32mp2',
          'consortium-pac-imx9',
          'consortium-pmi-scmi',
          'consortium-pmi-cmse',
        ],
        href: `${docs}/support/index.html`,
      },
      {
        name: 'Communication',
        desc: 'Typed messages and firmware logs between cores and chips.',
        crates: [
          'consortium-ipc-memory',
          'consortium-ipc-rpmsg',
          'consortium-ipc-uart',
          'consortium-ipc-can',
          'consortium-dbg-memory',
          'consortium-dbg-rpmsg',
        ],
        href: `${docs}/communication/index.html`,
      },
      {
        name: 'Expansion',
        desc: 'OP-TEE commands as Rust functions, and an HMI bridge for WebKit and PocketJS.',
        crates: [
          'consortium-tee',
          'consortium-hmi',
          'consortium-hmi-webkit',
          'consortium-hmi-pocket',
        ],
        note: 'Host tests only so far.',
        href: `${docs}/expansion/index.html`,
      },
    ],
    kernel: {
      name: 'Contract kernel',
      desc: 'Memory regions, doorbells, transport traits, codecs, interrupts and bus traits. No chip’s drivers and no protocol.',
      crates: ['consortium-core', 'consortium-hal', 'consortium-macros'],
      href: `${docs}/kernel/index.html`,
    },
    more: { label: 'Read the architecture', href: `${docs}/dev/architecture.html` },
  },

  roadmap: {
    id: 'roadmap',
    title: 'A release every 42 days',
    lede: 'The date is fixed. Work that is not finished moves to the next release.',
    releases: [
      {
        version: 'v0.10',
        date: '2027-02-11',
        dateLabel: '11 February 2027',
        shows: 'C headers for message types, OP-TEE tests in CI, chip data for i.MX 91 and 937.',
      },
      {
        version: 'v0.11',
        date: '2027-03-25',
        dateLabel: '25 March 2027',
        shows: 'Boot files that build with Yocto, and a C transport API.',
      },
      {
        version: 'v0.12',
        date: '2027-05-06',
        dateLabel: '6 May 2027',
        shows: 'Reference boards that boot from a clean `bitbake`, and five restarts in a row.',
      },
      {
        version: 'v0.13',
        date: '2027-06-17',
        dateLabel: '17 June 2027',
        shows: 'Edit a manifest from the command line with `csti add`. Audio on SAI.',
      },
    ],
    later:
      'Later in 2027: a web editor for the manifest, wired links between boards, HMI on a real display, generated KiCad parts, NPU inference and coordinated suspend.',
    more: { label: 'See the 2027 roadmap', href: `${docs}/dev/roadmap/index.html` },
  },

  start: {
    id: 'start',
    title: 'Try it without a board',
    lede: 'Checking a manifest needs neither a board nor a kernel tree. A full build runs on Linux with your board’s kernel tree.',
    commands: [
      { cmd: 'cargo install csti', desc: 'Install the command-line tool.' },
      {
        cmd: 'csti new my-soc --chip stm32mp257f',
        desc: 'Create a manifest with application, firmware and shared crates.',
      },
      { cmd: 'csti check', desc: 'Check the manifest and both programs.' },
      { cmd: 'csti build --linux <DIR>', desc: 'Build everything into `dist/`.' },
    ],
    links: [
      { label: 'Getting started', href: `${docs}/content/guide/getting-started.html` },
      { label: 'Examples', href: `${github}/tree/main/examples` },
    ],
  },

  footer: {
    copyright: '© 2026 Consortium project. Apache-2.0.',
    links: [
      { label: 'Docs', href: docs },
      { label: 'Changelog', href: `${docs}/dev/changelog/index.html` },
      { label: 'GitHub', href: github },
      { label: 'crates.io', href: 'https://crates.io/crates/consortium-core' },
    ],
  },
}
