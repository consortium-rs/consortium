/**
 * Draws a chip package from the ball maps in `consortium-data`, with the pads
 * one manifest assigns picked out. One SVG unit is 50 µm.
 */

import type { PackageFigure, Side } from '../content/types.ts'
import { escapeHtml as esc } from './highlight.ts'

export interface PackageData {
  /** Ball to pad name. */
  balls: Record<string, string>
  /** Ball to position in micrometres: X right, Y up, origin at the center. */
  xy: Record<string, [number, number]>
}

const UNIT_UM = 50
/** Room outside the body for a two-line callout. */
const MARGIN = 44

const SIDE_NAMES: Record<Side, string> = { linux: 'Linux', firmware: 'firmware' }

function padKind(name: string): string {
  if (/^(VSS|VDD|VCC|VREF)/.test(name)) return 'supply'
  return /^P[A-Z]\d+$/.test(name) ? 'io' : 'fixed'
}

/** Linux pads are squares and firmware pads circles, so color is not alone. */
function assignedPad(side: Side, x: number, y: number): string {
  return side === 'linux'
    ? `<rect class="pad-linux" x="${x - 4.6}" y="${y - 4.6}" width="9.2" height="9.2" rx="1.5"/>`
    : `<circle class="pad-firmware" cx="${x}" cy="${y}" r="5"/>`
}

export function packageMap(figure: PackageFigure, data: PackageData): string {
  const half = figure.bodyUm / UNIT_UM / 2
  const at = (ball: string): [number, number] => {
    const xy = data.xy[ball]
    if (!xy) throw new Error(`no coordinates for ball ${ball}`)
    return [xy[0] / UNIT_UM, -xy[1] / UNIT_UM]
  }
  const ballOf = new Map(Object.entries(data.balls).map(([ball, pad]) => [pad, ball]))

  const assigned = new Map<string, string>()
  const callouts: string[] = []
  for (const group of figure.groups) {
    const dir = group.edge === 'top' ? -1 : 1
    const bar = dir * (half + 10)
    const xs: number[] = []
    const names: [x: number, pad: string][] = []
    const lines: string[] = []
    for (const [pad, signal] of Object.entries(group.pads)) {
      const ball = ballOf.get(pad)
      if (!ball) throw new Error(`${figure.ballMap} has no pad ${pad}`)
      const [x, y] = at(ball)
      xs.push(x)
      names.push([x, pad])
      lines.push(`M${x} ${y}V${bar}`)
      assigned.set(
        ball,
        `<g data-ball="${esc(`${ball} is ${pad}: ${signal}, ${SIDE_NAMES[group.side]}`)}">${assignedPad(group.side, x, y)}</g>`,
      )
    }
    lines.push(`M${Math.min(...xs)} ${bar}H${Math.max(...xs)}`)
    const pads = names
      .toSorted(([a], [b]) => a - b)
      .map(([, pad]) => pad)
      .join('  ')
    const [first, second] = dir < 0 ? [bar - 19, bar - 7] : [bar + 15, bar + 28]
    const x = Math.min(...xs)
    callouts.push(`
    <path class="leader leader-${group.side}" d="${lines.join('')}"/>
    <text class="callout" x="${x}" y="${first}">${esc(group.label)}</text>
    <text class="callout-pads" x="${x}" y="${second}">${esc(pads)}</text>`)
  }

  const balls = Object.entries(data.balls)
    .filter(([ball]) => !assigned.has(ball))
    .map(([ball, pad]) => {
      const [x, y] = at(ball)
      return `<circle class="ball ball-${padKind(pad)}" cx="${x}" cy="${y}" r="3.1" data-ball="${esc(`${ball} is ${pad}`)}"/>`
    })
    .join('')

  const box = [-half - 2, -half - MARGIN, half * 2 + 4, (half + MARGIN) * 2].join(' ')
  return `
  <svg class="package" viewBox="${box}" role="img" aria-label="${esc(figure.alt)}">
    <rect class="body" x="${-half}" y="${-half}" width="${half * 2}" height="${half * 2}" rx="5"/>
    ${callouts.join('')}
    ${balls}
    ${[...assigned.values()].join('')}
  </svg>`
}
