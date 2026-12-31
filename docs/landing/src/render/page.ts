/**
 * Renders `site` to static HTML. Runs at build time (and on every dev request)
 * from the `landing-prerender` plugin in `vite.config.ts`, so the shipped page
 * is plain HTML and the only client script is `src/main.ts`.
 *
 * Layout and markup live here; words live in `src/content/site.ts`.
 */

import type { CodePanel, Layer, Link, Result, SectionHead, Side, Site } from '../content/types.ts'
import { escapeHtml as esc, highlight } from './highlight.ts'
import { packageMap, type PackageData } from './package-map.ts'

export interface Sources {
  snippet: (file: string) => string
  package: (ballMap: string, coordinates: string) => PackageData
}

/** Escapes text and turns `backticks` into inline code. */
function rich(text: string): string {
  return esc(text)
    .replaceAll('i.MX ', 'i.MX&nbsp;')
    .replace(/`([^`]+)`/g, '<code>$1</code>')
}

function link({ label, href }: Link, cls = ''): string {
  const attrs = /^https?:\/\//.test(href) ? ' rel="noopener"' : ''
  return `<a href="${esc(href)}"${cls ? ` class="${cls}"` : ''}${attrs}>${esc(label)}</a>`
}

function crateLink(name: string): string {
  return `<a class="crate" href="https://crates.io/crates/${esc(name)}" rel="noopener">${esc(name)}</a>`
}

// Lucide-style 24×24 stroke icons. CSS shows the one for the current theme.
const MOON =
  '<svg class="icon icon-moon" viewBox="0 0 24 24" aria-hidden="true"><path d="M20.985 12.486a9 9 0 1 1-9.473-9.472c.405-.022.617.46.402.803a6 6 0 0 0 8.268 8.268c.344-.215.825-.004.803.401"/></svg>'
const SUN =
  '<svg class="icon icon-sun" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/></svg>'
const CHECK =
  '<svg class="icon icon-check" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>'

function logo(): string {
  return '<span class="logo-mark" aria-hidden="true"><span class="a"></span><span class="b"></span></span>'
}

const SIDE_LABELS: Record<Side, string> = { linux: 'Linux', firmware: 'Firmware' }

function sideKey(side: Side): string {
  return `<span class="side"><span class="mark mark-${side}" aria-hidden="true"></span>${SIDE_LABELS[side]}</span>`
}

function code(panel: CodePanel, sources: Sources): string {
  const source = sources.snippet(panel.snippet).trimEnd()
  return `
  <figure class="listing${panel.side ? ` listing-${panel.side}` : ''}">
    <figcaption><span>${esc(panel.title)}</span>${panel.side ? sideKey(panel.side) : ''}</figcaption>
    <pre tabindex="0"><code>${highlight(source, panel.lang)}</code></pre>
  </figure>`
}

function head(h: SectionHead): string {
  return `
  <header class="head">
    <h2>${esc(h.title)}</h2>
    <p>${rich(h.lede)}</p>
  </header>`
}

function section(h: SectionHead, body: string, cls = ''): string {
  return `
<section id="${h.id}"${cls ? ` class="${cls}"` : ''}>
  <div class="wrap">
    ${head(h)}
    ${body}
  </div>
</section>`
}

// ── Sections ────────────────────────────────────────────────────────────────

function nav(site: Site): string {
  const links = [...site.nav, { label: 'GitHub', href: site.links.github }]
    .map((l) => link(l))
    .join('')
  return `
<header class="top">
  <div class="wrap">
    <a href="#top" class="brand">${logo()}<span>Consortium</span></a>
    <nav class="nav-links" aria-label="Main">${links}</nav>
    <button class="theme-toggle" id="theme-toggle" type="button" aria-label="Switch theme">${MOON}${SUN}</button>
    <details class="menu">
      <summary>Menu</summary>
      <nav aria-label="Main, compact">${links}</nav>
    </details>
  </div>
</header>`
}

function hero(site: Site, sources: Sources): string {
  const h = site.hero
  const f = h.figure
  return `
<section class="hero" id="top">
  <div class="wrap">
    <div class="hero-text">
      <h1>${esc(h.title)}</h1>
      <p class="lede">${rich(h.lede)}</p>
      <div class="actions">
        ${link(h.primary, 'button')}
        <span class="install"><code>${esc(h.install)}</code><button type="button" data-copy="${esc(h.install)}">Copy</button></span>
      </div>
      <p class="status">${link(h.status)} ${esc(h.statusNote)}</p>
    </div>
    <figure class="hero-figure">
      ${packageMap(f, sources.package(f.ballMap, f.coordinates))}
      <figcaption data-readout>${esc(f.caption)}</figcaption>
    </figure>
  </div>
</section>`
}

function manifest(site: Site, sources: Sources): string {
  const m = site.manifest
  return section(
    m,
    `
    <div class="manifest-grid">
      ${code(m.code, sources)}
      <div>
        <h3>${rich(m.outputsTitle)}</h3>
        <dl class="defs">${m.outputs.map((o) => `<div><dt><code>${esc(o.name)}</code></dt><dd>${rich(o.desc)}</dd></div>`).join('')}</dl>
      </div>
    </div>`,
  )
}

function check(site: Site, sources: Sources): string {
  const c = site.check
  const tabs = c.mistakes
    .map(
      (m, i) =>
        `<button type="button" role="tab" id="mistake-${i}" aria-controls="diag-${i}" aria-selected="${i === 0}" tabindex="${i === 0 ? 0 : -1}">${esc(m.label)}</button>`,
    )
    .join('')
  const panels = c.mistakes
    .map((m, i) => {
      const source = sources.snippet(m.snippet).trimEnd()
      const split = source.indexOf('\n')
      // The message wraps; the code frame must not, or its carets move.
      const [, label, message] = /^(error\[\w+\]): (.*)$/.exec(source.slice(0, split)) ?? []
      return `
      <div role="tabpanel" id="diag-${i}" aria-labelledby="mistake-${i}"${i === 0 ? '' : ' hidden'}>
        <p class="diag-message"><strong>${esc(label ?? '')}:</strong> ${esc(message ?? '')}</p>
        <pre tabindex="0"><code>${highlight(source.slice(split + 1), 'diag')}</code></pre>
      </div>`
    })
    .join('')
  return section(
    c,
    `
    <div class="mistakes" data-tabs>
      <div role="tablist" aria-label="Mistakes" aria-orientation="vertical">${tabs}</div>
      <div class="diag">${panels}</div>
    </div>
    <p class="note">${rich(c.footnote)}</p>`,
    'band',
  )
}

function codeSection(site: Site, sources: Sources): string {
  const c = site.code
  return section(
    c,
    `
    <div class="exchange">
      <div class="exchange-shared">${code(c.shared, sources)}</div>
      ${c.sides.map((s) => code(s, sources)).join('')}
      <div class="exchange-log">
        ${code(c.log, sources)}
        <p class="note">${rich(c.logNote)}</p>
      </div>
    </div>`,
  )
}

function transports(site: Site): string {
  const t = site.transports
  const rows = t.items
    .map(
      (it) => `
        <tr>
          <th scope="row">${esc(it.name)}${crateLink(it.crate)}</th>
          <td class="how" data-label="How">${rich(it.how)}</td>
          <td data-label="Woken by">${esc(it.wake)}</td>
          <td data-label="Largest message">${esc(it.size)}</td>
          <td data-label="Tested">${it.onHardware ? `<span class="passed">${CHECK}${esc(it.tested)}</span>` : esc(it.tested)}</td>
        </tr>`,
    )
    .join('')
  return section(
    t,
    `
    <table class="stacking">
      <thead><tr><th scope="col">Transport</th><th scope="col">How it works</th><th scope="col">Woken by</th><th scope="col">Largest message</th><th scope="col">Tested</th></tr></thead>
      <tbody>${rows}</tbody>
    </table>
    <p class="note">${rich(t.footnote)}</p>`,
  )
}

const RESULTS: Record<Result, string> = {
  pass: `<span class="passed">${CHECK}Passed</span>`,
  'not-run': '<span class="absent">Not run</span>',
  'no-suite': '<span class="absent">No test yet</span>',
}

function boards(site: Site): string {
  const b = site.boards
  const rows = b.checks
    .map(
      (c) =>
        `<tr><th scope="row">${esc(c.name)}</th>${c.results.map((r) => `<td>${RESULTS[r]}</td>`).join('')}</tr>`,
    )
    .join('')
  const max = Math.max(...b.latency.rows.map((r) => r.us))
  const bars = b.latency.rows
    .map(
      (r) => `
        <tr>
          <th scope="row">${esc(r.board)}<span>${esc(r.placement)}</span></th>
          <td><span class="bar${r.onChip ? ' bar-on-chip' : ''}" style="--share: ${(r.us / max).toFixed(4)}"></span><span class="value">${r.us} µs</span></td>
        </tr>`,
    )
    .join('')
  const chips = b.chips.items
    .map(
      (c) =>
        `<tr><th scope="row">${esc(c.name)}<span>${esc(c.firmwareCore)}</span></th><td>${c.tested ? `<span class="passed">${CHECK}${esc(c.status)}</span>` : esc(c.status)}</td></tr>`,
    )
    .join('')
  return section(
    b,
    `
    <div class="scroll" tabindex="0" role="region" aria-label="Board results">
      <table class="results">
        <thead><tr><th scope="col">Check</th>${b.columns.map((c) => `<th scope="col">${esc(c)}</th>`).join('')}</tr></thead>
        <tbody>${rows}</tbody>
      </table>
    </div>
    <p class="note">${rich(b.footnote)} ${link(b.evidence)}</p>
    <div class="pair">
      <div>
        <h3>${esc(b.latency.title)}</h3>
        <p>${rich(b.latency.lede)}</p>
        <table class="bars"><tbody>${bars}</tbody></table>
        <p class="note">${rich(b.latency.footnote)}</p>
      </div>
      <div>
        <h3>${esc(b.chips.title)}</h3>
        <p>${rich(b.chips.lede)}</p>
        <table class="chips"><tbody>${chips}</tbody></table>
      </div>
    </div>`,
    'band',
  )
}

function faults(site: Site): string {
  const f = site.faults
  return section(
    f,
    `
    <div class="faults">
      ${f.items.map((i) => `<div><h3>${esc(i.title)}</h3><p>${rich(i.desc)}</p></div>`).join('')}
    </div>
    <div class="checkers">
      <div>
        <h3>${esc(f.checkersTitle)}</h3>
        <p>${link(f.more)}</p>
      </div>
      <dl class="defs">${f.checkers.map((c) => `<div><dt>${esc(c.tool)}</dt><dd>${rich(c.checks)}</dd></div>`).join('')}</dl>
    </div>`,
  )
}

function layer(l: Layer, cls: string): string {
  return `
    <div class="layer ${cls}">
      <div>
        <h3>${link({ label: l.name, href: l.href })}</h3>
        <p>${rich(l.desc)}${l.note ? ` <em>${rich(l.note)}</em>` : ''}</p>
      </div>
      <ul>${l.crates.map((c) => `<li>${crateLink(c)}</li>`).join('')}</ul>
    </div>`
}

function architecture(site: Site): string {
  const a = site.architecture
  return section(
    a,
    `
    <div class="layers">
      ${layer(a.roots, 'layer-wide')}
      ${a.layers.map((l) => layer(l, 'layer-column')).join('')}
      ${layer(a.kernel, 'layer-wide layer-kernel')}
    </div>
    <p class="note">${link(a.more)}</p>`,
  )
}

function roadmap(site: Site): string {
  const r = site.roadmap
  return section(
    r,
    `
    <ol class="releases">
      ${r.releases.map((x) => `<li><h3>${esc(x.version)}</h3><time datetime="${esc(x.date)}">${esc(x.dateLabel)}</time><p>${rich(x.shows)}</p></li>`).join('')}
    </ol>
    <p class="note">${rich(r.later)} ${link(r.more)}</p>`,
    'band',
  )
}

function start(site: Site): string {
  const s = site.start
  return section(
    s,
    `
    <ol class="commands">
      ${s.commands.map((c) => `<li><code>${esc(c.cmd)}</code><span>${rich(c.desc)}</span></li>`).join('')}
    </ol>
    <div class="actions">${s.links.map((l, i) => link(l, i === 0 ? 'button' : 'button button-quiet')).join('')}</div>`,
  )
}

function footer(site: Site): string {
  return `
<footer>
  <div class="wrap">
    <span class="brand-small">${logo()}<span>${esc(site.footer.copyright)}</span></span>
    <nav aria-label="Footer">${site.footer.links.map((l) => link(l)).join('')}</nav>
  </div>
</footer>`
}

export function renderBody(site: Site, sources: Sources): string {
  return [
    nav(site),
    '<main>',
    hero(site, sources),
    manifest(site, sources),
    check(site, sources),
    codeSection(site, sources),
    transports(site),
    boards(site),
    faults(site),
    architecture(site),
    roadmap(site),
    start(site),
    '</main>',
    footer(site),
  ].join('\n')
}

export function renderHead(site: Site): string {
  const { title, description, url } = site.meta
  return `
    <title>${esc(title)}</title>
    <meta name="description" content="${esc(description)}">
    <link rel="canonical" href="${esc(url)}">
    <meta property="og:title" content="${esc(title)}">
    <meta property="og:description" content="${esc(description)}">
    <meta property="og:url" content="${esc(url)}">
    <meta property="og:type" content="website">`
}
