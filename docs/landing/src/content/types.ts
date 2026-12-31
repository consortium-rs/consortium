/**
 * Shape of the landing page content. `site.ts` fills it in; the renderer in
 * `src/render/page.ts` turns it into static HTML at build time.
 *
 * Any `string` field documented as "rich" accepts `inline code` in backticks.
 * Everything else is plain text and is escaped.
 */

/** Syntax highlighters available to code panels. */
export type Lang = 'rust' | 'toml' | 'log' | 'diag'

/** Which side of the chip something belongs to. Sets its color and mark. */
export type Side = 'linux' | 'firmware'

/** The chips the running example is shown for. Snippets live in a folder per id. */
export type TargetId = 'stm32mp257' | 'mimx9352' | 'mimx9596'

/** One version of the running example: a chip, its board and its pins. */
export interface Target {
  id: TargetId
  /** Family name, e.g. "i.MX 93". */
  name: string
  /** Full ordering code of the chip on the board. */
  part: string
  board: string
  /** Name `csti new --chip` takes. */
  chip: string
  figure: PackageFigure
  /** Rich text. What the manifest assigns, below the manifest's lede. */
  summary: string
}

export interface Link {
  label: string
  href: string
}

export interface CodePanel {
  /** File name shown above the code. */
  title: string
  /** File name under `src/snippets/`, or under the chip's folder if `perTarget`. */
  snippet: string
  lang: Lang
  /** One snippet per chip, e.g. `mimx9352/manifest.toml`. */
  perTarget?: boolean
  /** Marks the panel as one core's program. */
  side?: Side
}

export interface SectionHead {
  /** Anchor id used by the nav. */
  id: string
  title: string
  /** Rich text. */
  lede: string
}

/** Pads of one peripheral, drawn on the package in the hero. */
export interface PadGroup {
  side: Side
  /** Line one of the callout, e.g. "SPI1 on the Cortex-M33". */
  label: string
  /** Pad name to signal, e.g. `{ PD1: 'SPI1 MISO' }`. */
  pads: Record<string, string>
  /** Which edge of the package the callout sits on. */
  edge: 'top' | 'bottom'
}

export interface PackageFigure {
  /** File stems in `crates/consortium-data/database/packages/`. */
  ballMap: string
  coordinates: string
  /** Body width in micrometres. */
  bodyUm: number
  groups: PadGroup[]
  /** Text alternative for the drawing. */
  alt: string
  caption: string
}

export interface Output {
  /** Path or item name, shown as code. */
  name: string
  /** Rich text. */
  desc: string
}

export interface Mistake {
  label: string
  /** File name in each chip's snippet folder. */
  snippet: string
}

export interface Transport {
  name: string
  crate: string
  /** Rich text. */
  how: string
  wake: string
  /** Largest typed message, or how it is bounded. */
  size: string
  tested: string
  onHardware: boolean
}

export type Result = 'pass' | 'not-run' | 'blocked' | 'no-suite'

export interface Check {
  name: string
  /** One result per board, in the order of `boards.columns`. */
  results: Result[]
}

export interface Latency {
  board: string
  placement: string
  /** Mean round trip in microseconds. */
  us: number
  /** Buffers and code in on-chip memory. */
  onChip: boolean
}

export interface Chip {
  name: string
  firmwareCore: string
  status: string
  tested: boolean
}

export interface Fault {
  title: string
  /** Rich text. */
  desc: string
}

export interface Checker {
  tool: string
  /** Rich text. */
  checks: string
}

export interface Layer {
  name: string
  desc: string
  /** crates.io names. */
  crates: string[]
  /** Rich text shown after the crates, e.g. what has not run on hardware. */
  note?: string
  href: string
}

export interface Release {
  version: string
  /** ISO date. After `cycles.dayZero`, the build fails unless releases are 42 days apart. */
  date: string
  shows: string
}

/** A log excerpt from a board. */
export interface Run {
  label: string
  /** File name in each chip's snippet folder. */
  snippet: string
  /** Set when the run exists on one board only. It then shows whichever chip is selected. */
  only?: TargetId
  /** Rich text. What the lines mean. */
  note: string
}

export interface Command {
  /** `{chip}` becomes the selected chip's name. */
  cmd: string
  /** Rich text. */
  desc: string
}

export interface Site {
  meta: { title: string; description: string; url: string }
  links: { github: string; docs: string }
  nav: Link[]
  /** Versions of the example. The first is shown until the reader picks another. */
  targets: { label: string; items: [Target, ...Target[]] }
  hero: {
    title: string
    /** Rich text. */
    lede: string
    install: string
    primary: Link
    status: Link
    statusNote: string
  }
  manifest: SectionHead & { code: CodePanel; outputsTitle: string; outputs: Output[] }
  check: SectionHead & { mistakes: Mistake[]; footnote: string }
  code: SectionHead & {
    shared: CodePanel
    sides: CodePanel[]
    logs: { title: string; lede: string; items: Run[] }
  }
  transports: SectionHead & { items: Transport[]; footnote: string }
  boards: SectionHead & {
    runs: { title: string; lede: string; items: Run[] }
    columns: string[]
    checks: Check[]
    footnote: string
    latency: { title: string; lede: string; rows: Latency[]; footnote: string }
    chips: { title: string; lede: string; items: Chip[] }
    evidence: Link
  }
  faults: SectionHead & { items: Fault[]; checkersTitle: string; checkers: Checker[]; more: Link }
  architecture: SectionHead & { roots: Layer; layers: Layer[]; kernel: Layer; more: Link }
  roadmap: SectionHead & {
    /** The latest published version. */
    released: string
    /** Heading for the releases up to `cycles.dayZero`. */
    before: string
    cycles: { title: string; dayZero: string }
    releases: Release[]
    links: Link[]
  }
  start: SectionHead & { commands: Command[]; links: Link[] }
  footer: { copyright: string; links: Link[] }
}
