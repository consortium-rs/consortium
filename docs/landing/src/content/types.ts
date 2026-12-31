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

export interface Link {
  label: string
  href: string
}

export interface CodePanel {
  /** File name shown above the code. */
  title: string
  /** File name under `src/snippets/`. */
  snippet: string
  lang: Lang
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

export type Result = 'pass' | 'not-run' | 'no-suite'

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
  /** ISO date of the release. */
  date: string
  dateLabel: string
  shows: string
}

export interface Command {
  cmd: string
  /** Rich text. */
  desc: string
}

export interface Site {
  meta: { title: string; description: string; url: string }
  links: { github: string; docs: string }
  nav: Link[]
  hero: {
    title: string
    /** Rich text. */
    lede: string
    install: string
    primary: Link
    status: Link
    statusNote: string
    figure: PackageFigure
  }
  manifest: SectionHead & { code: CodePanel; outputsTitle: string; outputs: Output[] }
  check: SectionHead & { mistakes: Mistake[]; footnote: string }
  code: SectionHead & { shared: CodePanel; sides: CodePanel[]; log: CodePanel; logNote: string }
  transports: SectionHead & { items: Transport[]; footnote: string }
  boards: SectionHead & {
    columns: string[]
    checks: Check[]
    footnote: string
    latency: { title: string; lede: string; rows: Latency[]; footnote: string }
    chips: { title: string; lede: string; items: Chip[] }
    evidence: Link
  }
  faults: SectionHead & { items: Fault[]; checkersTitle: string; checkers: Checker[]; more: Link }
  architecture: SectionHead & { roots: Layer; layers: Layer[]; kernel: Layer; more: Link }
  roadmap: SectionHead & { releases: Release[]; later: string; more: Link }
  start: SectionHead & { commands: Command[]; links: Link[] }
  footer: { copyright: string; links: Link[] }
}
