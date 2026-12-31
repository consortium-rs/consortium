/**
 * Renders `site` to static HTML. Runs at build time (and on every dev request)
 * from the `landing-prerender` plugin in `vite.config.ts`, so the shipped page
 * is plain HTML and the only client script is `src/main.ts`.
 *
 * Layout and markup live here; words live in `src/content/site.ts`.
 */

import type {
  CodePanel,
  Layer,
  Link,
  Release,
  Result,
  Run,
  SectionHead,
  Side,
  Site,
  Target,
  TargetId,
} from '../content/types.ts'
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

/** Renders once per chip. `renderHead` writes the CSS that shows the selected one. */
function perTarget(site: Site, render: (t: Target) => string, tag = 'div'): string {
  return site.targets.items.map((t) => `<${tag} data-for="${t.id}">${render(t)}</${tag}>`).join('')
}

/** The chip switch. It appears where the choice changes the content; all copies stay in step. */
function targetSwitch(site: Site, place: string): string {
  const options = site.targets.items
    .map(
      (t, i) =>
        `<label><input type="radio" name="target-${place}" value="${t.id}"${i === 0 ? ' checked' : ''}><span>${esc(t.name)}</span><code>${esc(t.part)}</code></label>`,
    )
    .join('')
  return `<fieldset class="targets"><legend>${esc(site.targets.label)}</legend><div>${options}</div></fieldset>`
}

function code(panel: CodePanel, sources: Sources, target?: Target): string {
  const file = target ? `${target.id}/${panel.snippet}` : panel.snippet
  const source = sources.snippet(file).trimEnd()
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
  const frame = Math.max(...site.targets.items.map((t) => t.figure.bodyUm))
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
    <div class="hero-figure">
      ${targetSwitch(site, 'hero')}
      ${perTarget(
        site,
        ({ figure: f }) => `
      <figure data-package>
        ${packageMap(f, sources.package(f.ballMap, f.coordinates), frame)}
        <figcaption data-readout>${esc(f.caption)}</figcaption>
      </figure>`,
      )}
    </div>
  </div>
</section>`
}

function manifest(site: Site, sources: Sources): string {
  const m = site.manifest
  return section(
    m,
    `
    ${targetSwitch(site, 'manifest')}
    <div class="manifest-grid">
      <div class="versions">${perTarget(site, (t) => `<p class="summary">${rich(t.summary)}</p>${code(m.code, sources, t)}`)}</div>
      <div>
        <h3>${rich(m.outputsTitle)}</h3>
        <dl class="defs">${m.outputs.map((o) => `<div><dt><code>${esc(o.name)}</code></dt><dd>${rich(o.desc)}</dd></div>`).join('')}</dl>
      </div>
    </div>`,
  )
}

/** A vertical tab list. `id` must be unique on the page. */
function tabs(id: string, label: string, items: { label: string; body: string }[]): string {
  const buttons = items
    .map(
      (it, i) =>
        `<button type="button" role="tab" id="${id}-${i}" aria-controls="${id}-panel-${i}" aria-selected="${i === 0}" tabindex="${i === 0 ? 0 : -1}">${esc(it.label)}</button>`,
    )
    .join('')
  const panels = items
    .map(
      (it, i) =>
        `<div role="tabpanel" id="${id}-panel-${i}" aria-labelledby="${id}-${i}"${i === 0 ? '' : ' hidden'}>${it.body}</div>`,
    )
    .join('')
  return `
    <div class="tabs" data-tabs>
      <div role="tablist" aria-label="${esc(label)}" aria-orientation="vertical">${buttons}</div>
      <div class="panels">${panels}</div>
    </div>`
}

/** Log excerpts with a chip switch. `id` must be unique on the page. */
function runs(
  id: string,
  site: Site,
  sources: Sources,
  r: { title: string; lede: string; items: Run[] },
): string {
  const log = (target: TargetId, file: string): string =>
    `<pre tabindex="0"><code>${highlight(sources.snippet(`${target}/${file}`).trimEnd(), 'log')}</code></pre>`
  const items = r.items.map((run) => ({
    label: run.label,
    body: `<p class="run-note">${rich(run.note)}</p>${
      run.only ? log(run.only, run.snippet) : perTarget(site, (t) => log(t.id, run.snippet))
    }`,
  }))
  return `
    <div class="runs">
      <h3>${esc(r.title)}</h3>
      <p>${rich(r.lede)}</p>
      ${targetSwitch(site, id)}
      ${tabs(id, r.title, items)}
    </div>`
}

function check(site: Site, sources: Sources): string {
  const c = site.check
  const diagnostic = (file: string): string => {
    const source = sources.snippet(file).trimEnd()
    const split = source.indexOf('\n')
    // The message wraps; the code frame must not, or its carets move.
    const [, label, message] = /^(error\[\w+\]): (.*)$/.exec(source.slice(0, split)) ?? []
    if (!label || !message) throw new Error(`${file} does not start with a csti error`)
    return `
        <p class="diag-message"><strong>${esc(label)}:</strong> ${esc(message)}</p>
        <pre tabindex="0"><code>${highlight(source.slice(split + 1), 'diag')}</code></pre>`
  }
  const items = c.mistakes.map((m) => ({
    label: m.label,
    body: perTarget(site, (t) => diagnostic(`${t.id}/${m.snippet}`)),
  }))
  return section(
    c,
    `
    ${targetSwitch(site, 'check')}
    ${tabs('mistake', 'Mistakes', items)}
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
    </div>
    ${runs('log', site, sources, c.logs)}`,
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
  blocked: '<span class="absent">Blocked by board image</span>',
  'no-suite': '<span class="absent">No test yet</span>',
}

function boards(site: Site, sources: Sources): string {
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
    ${runs('run', site, sources, b.runs)}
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

const CYCLE_DAYS = 42

function roadmap(site: Site): string {
  const r = site.roadmap
  const latest = r.releases.findIndex((x) => x.version === r.released)
  if (latest < 0) throw new Error(`${r.released} is not in the release list`)
  const item = (x: Release, i: number, day?: number): string => {
    const label = new Date(x.date).toLocaleDateString('en-GB', {
      dateStyle: 'long',
      timeZone: 'UTC',
    })
    const state = i < latest ? 'released' : i === latest ? 'released latest' : 'planned'
    const note = [day === undefined ? '' : `Day ${day}`, i === latest ? 'Latest' : '']
      .filter(Boolean)
      .join(', ')
    return `<li class="${state}"><h4>${esc(x.version)}</h4><time datetime="${esc(x.date)}">${label}</time>${note ? `<span>${note}</span>` : ''}<p>${rich(x.shows)}</p></li>`
  }
  const before: string[] = []
  const cycles: string[] = []
  r.releases.forEach((x, i) => {
    const day = (Date.parse(x.date) - Date.parse(r.cycles.dayZero)) / 86_400_000
    if (day <= 0) {
      before.push(item(x, i))
      return
    }
    const due = (cycles.length + 1) * CYCLE_DAYS
    if (day !== due) throw new Error(`${x.version} is on day ${day}, not day ${due}`)
    cycles.push(item(x, i, day))
  })
  const group = (title: string, items: string[]): string =>
    `<div><h3>${esc(title)}</h3><ol class="releases">${items.join('')}</ol></div>`
  return section(
    r,
    `
    <div class="scroll timeline" tabindex="0" role="region" aria-label="${esc(r.title)}">
      ${group(r.before, before)}
      ${group(r.cycles.title, cycles)}
    </div>
    <p class="note">${r.links.map((l) => link(l)).join(' ')}</p>`,
    'band',
  )
}

function start(site: Site): string {
  const s = site.start
  const command = (cmd: string): string =>
    esc(cmd).replace('{chip}', () => perTarget(site, (t) => esc(t.chip), 'span'))
  return section(
    s,
    `
    <ol class="commands">
      ${s.commands.map((c) => `<li><code>${command(c.cmd)}</code><span>${rich(c.desc)}</span></li>`).join('')}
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
    boards(site, sources),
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
  // Without a selection, which also means without JavaScript, the first chip shows.
  const [first, ...others] = site.targets.items
  const hidden = [
    ...others.map((t) => `:root:not([data-target]) [data-for='${t.id}']`),
    ...[first, ...others].map(
      (t) => `:root[data-target='${t.id}'] [data-for]:not([data-for='${t.id}'])`,
    ),
  ]
  const ids = JSON.stringify(site.targets.items.map((t) => t.id))
  return `
    <title>${esc(title)}</title>
    <meta name="description" content="${esc(description)}">
    <link rel="canonical" href="${esc(url)}">
    <meta property="og:title" content="${esc(title)}">
    <meta property="og:description" content="${esc(description)}">
    <meta property="og:url" content="${esc(url)}">
    <meta property="og:type" content="website">
    <style>${hidden.join(',')}{display:none}</style>
    <script>
      // Apply the linked (?chip=) or saved chip before first paint.
      try {
        const id = new URLSearchParams(location.search).get('chip') ?? localStorage.getItem('chip')
        if (${ids}.includes(id)) document.documentElement.dataset.target = id
      } catch {}
    </script>`
}
