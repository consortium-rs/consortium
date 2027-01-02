// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

// The view data is inert JSON. Only text nodes receive manifest strings.
const $ = (s) => document.querySelector(s)
const canvas = $('#canvas'),
  aside = $('aside'),
  search = $('input')
function add(parent, tag, text) {
  const el = document.createElement(tag)
  if (text != null) el.textContent = text
  parent.append(el)
  return el
}
function svg(parent, tag, attrs) {
  const el = document.createElementNS('http://www.w3.org/2000/svg', tag)
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v)
  parent.append(el)
  return el
}
function legend(items) {
  for (const [label, color] of Object.entries(items))
    add($('footer'), 'span', label).style.setProperty('--color', color)
}
function filter(title, items, change) {
  const select = document.createElement('select')
  select.setAttribute('aria-label', title)
  select.add(new Option(title, ''))
  for (const item of items) select.add(new Option(item, item))
  select.onchange = change
  $('#count').before(select)
  return select
}
const matches = (s) => s.toLowerCase().includes(search.value.trim().toLowerCase())
function count(n, total, label) {
  $('#count').textContent = n + ' of ' + total + ' ' + label
}
function field(label, value) {
  if (value == null || value === '') return
  add(aside, 'h3', label)
  add(aside, 'code', value)
}
function describe(title) {
  aside.replaceChildren()
  add(aside, 'h2', title)
}
function pathLabel(path) {
  return path
    ?.map((p) => (typeof p === 'number' ? '[' + p + ']' : p.includes('.') ? JSON.stringify(p) : p))
    .join('.')
}
function grant(g) {
  add(aside, 'section')
  field(g.owner + ' · ' + g.access, g.function || g.user || 'Claim')
  field('Manifest', pathLabel(g.path))
  if (g.board) field('Board', g.board.file + ' · ' + g.board.line)
}
function problems(indices, diagnostics) {
  for (const index of indices) {
    const d = diagnostics[index]
    field(d.code, d.message)
  }
}
function clockTree({ nodes }) {
  const byName = new Map(nodes.map((n) => [n.name, n]))
  const children = new Map()
  for (const n of nodes) {
    if (!children.has(n.parent)) children.set(n.parent, [])
    children.get(n.parent).push(n)
  }
  const tree = add(canvas, 'div')
  tree.className = 'tree'
  const edges = svg(tree, 'svg', {})
  const placed = new Map()
  let row = 0,
    width = 0
  function place(n, depth) {
    if (placed.has(n)) return
    const p = { x: 28 + depth * 248, y: 0 }
    placed.set(n, p)
    const first = row
    for (const child of children.get(n.name) || []) place(child, depth + 1)
    if (row === first) row++
    p.y = 24 + (first + row - 1) * 52
    width = Math.max(width, p.x + 222)
  }
  for (const n of nodes) if (!byName.has(n.parent)) place(n, 0)
  for (const n of nodes) place(n, 0)
  const height = row * 104 + 32
  tree.style.width = width + 'px'
  tree.style.height = height + 'px'
  edges.setAttribute('width', width)
  edges.setAttribute('height', height)
  const rateLabel = (n) => n.display ?? 'Unknown rate'
  function select(n, scroll = false) {
    const path = new Set()
    for (let p = n; p && !path.has(p); p = byName.get(p.parent)) path.add(p)
    for (const [key, p] of placed) {
      p.el.classList.toggle('active', path.has(key))
      p.el.classList.toggle('selected', n === key)
      if (p.edge) p.edge.setAttribute('stroke', path.has(key) ? '#00796f' : '#9aafb9')
    }
    if (scroll) placed.get(n).el.scrollIntoView({ block: 'center', inline: 'center' })
    describe(n.name)
    field(
      'Source path',
      [...path]
        .reverse()
        .map((x) => x.name)
        .join(' → '),
    )
    field(n.tag, rateLabel(n))
    field('Declared at', pathLabel(n.path))
    field('Accuracy', n.accuracy?.display ?? n.accuracy)
    for (const key of ['gate', 'setting', 'board']) {
      const v = n[key]
      if (v)
        field(
          key,
          typeof v === 'string'
            ? v
            : Object.entries(v)
                .map(([k, v]) => k + ' = ' + v)
                .join('\n'),
        )
    }
    for (const g of n.grants) grant(g)
    for (const r of n.requests)
      field(
        'Request',
        r.display +
          (r.source ? ' from ' + r.source : '') +
          '\nCheck ' +
          r.check +
          '\n' +
          pathLabel(r.path),
      )
    for (const e of n.expectations)
      field('Expectation', e.display + '\nCheck ' + e.check + '\n' + pathLabel(e.path))
  }
  for (const [n, p] of placed) {
    const parent = placed.get(byName.get(n.parent))
    if (parent)
      p.edge = svg(edges, 'path', {
        d: 'M' + (parent.x + 192) + ' ' + (parent.y + 42) + 'h28V' + (p.y + 42) + 'H' + p.x,
        stroke: '#9aafb9',
        fill: 'none',
        'stroke-width': 2,
      })
    const el = (p.el = add(tree, 'button'))
    el.className = 'node'
    el.title = n.name
    el.style.cssText = 'left:' + p.x + 'px;top:' + p.y + 'px;background:' + n.fill
    add(el, 'b', n.name)
    add(el, 'span', rateLabel(n))
    add(el, 'small', n.owners.join(', ') || n.tag)
    el.onclick = () => select(n)
  }
  let found = [],
    index = 0
  search.placeholder = 'Find a clock or owner'
  search.oninput = () => {
    found = nodes.filter((n) => matches(n.name + ' ' + n.owners.join(' ')))
    index = 0
    for (const [n, p] of placed) p.el.style.opacity = found.includes(n) ? 1 : 0.45
    count(found.length, nodes.length, 'clocks')
    if (found.length) select(found[0], true)
    else describe('No matching clocks')
  }
  search.onkeydown = (e) => {
    if (e.key === 'Enter' && found.length) select(found[++index % found.length], true)
  }
  count(nodes.length, nodes.length, 'clocks')
  if (placed.size) select(placed.keys().next().value)
  else describe('No clocks resolved')
  legend({
    Core: '#dbeafe',
    'Time driver': '#ffedd5',
    Platform: '#ede9fe',
    Board: '#dcfce7',
    Shared: '#f3e8ff',
    Unclaimed: '#f8fafc',
  })
}
function pinout(data, diagnostics) {
  const { balls, width_um: w, length_um: h, diameter_um: d } = data
  const drawing = svg(canvas, 'svg', {
    class: 'package',
    viewBox: [-w / 2 - 950, -h / 2 - 1050, w + 1900, h + 2100].join(' '),
  })
  svg(drawing, 'rect', {
    x: -w / 2,
    y: -h / 2,
    width: w,
    height: h,
    fill: 'white',
    stroke: '#567480',
    'stroke-width': 30,
    rx: 120,
  })
  const colors = {
    Assigned: '#008279',
    'General pad': '#83b1d5',
    'Dedicated pad': '#b5add3',
    Power: '#db3444',
    Ground: '#465461',
    Special: '#ccd6de',
    Diagnostic: '#ed970b',
  }
  const owners = new Set(),
    peripherals = new Set()
  const items = balls.map((b) => {
    const [x, y] = b.xy_um
    const kind = {
      power: 'Power',
      ground: 'Ground',
      general: 'General pad',
      dedicated: 'Dedicated pad',
      special: 'Special',
    }[b.kind]
    const status = b.diagnostics.length ? 'Diagnostic' : b.assignments.length ? 'Assigned' : kind
    const label = [
      b.ball,
      b.pad,
      kind,
      ...b.assignments.map((g) => g.function),
      ...b.functions,
      ...(b.peripherals || []),
    ].join(' ')
    const el = svg(drawing, 'circle', {
      cx: x,
      cy: -y,
      r: d / 2,
      fill: colors[status],
      tabindex: 0,
      role: 'button',
      'aria-label': label,
    })
    svg(el, 'title', {}).textContent = label
    if (b.ball === 'A1') {
      svg(drawing, 'text', {
        x,
        y: -h / 2 - 210,
        'text-anchor': 'middle',
        'font-size': 340,
        'font-weight': 650,
        fill: '#174459',
      }).textContent = 'A1'
      svg(drawing, 'circle', {
        cx: x,
        cy: -y,
        r: d / 2 + 65,
        stroke: '#174459',
        'stroke-width': 25,
        fill: 'none',
      })
    }
    const blocks = new Set(
      b.peripherals || b.functions.filter((f) => f.includes('_')).map((f) => f.split('_')[0]),
    )
    for (const g of b.assignments) owners.add(g.owner)
    for (const block of blocks) peripherals.add(block)
    function select() {
      drawing.querySelector('.active')?.classList.remove('active')
      el.classList.add('active')
      describe(b.ball + ' · ' + b.pad)
      field('Pin type', kind)
      field('Top view', data.package + '\n' + w / 1000 + ' × ' + h / 1000 + ' mm')
      field('Centre', `(${x}, ${y}) µm`)
      field('Diameter', d + ' µm')
      problems(b.diagnostics, diagnostics)
      for (const g of b.assignments) grant(g)
      if (b.peripherals?.length) field('Peripheral', b.peripherals.join('\n'))
      if (b.functions.length) field('Possible functions', b.functions.join('\n'))
    }
    el.onclick = select
    el.onfocus = select
    return { el, b, blocks, label, select }
  })
  const owner = filter(
    'All owners',
    [...owners].sort((a, b) => a.localeCompare(b)),
    refresh,
  )
  const block = filter(
    'All peripherals',
    [...peripherals].sort((a, b) => a.localeCompare(b)),
    refresh,
  )
  function refresh() {
    const found = items.filter(({ el, b, blocks, label }) => {
      const show =
        matches(label) &&
        (!owner.value || b.assignments.some((g) => g.owner === owner.value)) &&
        (!block.value || blocks.has(block.value))
      el.style.opacity = show ? 1 : 0.1
      el.setAttribute('tabindex', show ? 0 : -1)
      return show
    })
    count(found.length, items.length, 'balls')
    if (found.length) (found.find((item) => item.b.assignments.length) || found[0]).select()
    else describe('No matching balls')
  }
  search.placeholder = 'Find a ball, pad or signal'
  search.oninput = refresh
  refresh()
  legend(colors)
}
function resources({ columns, rows }, diagnostics) {
  const colors = {
    owner: '#bceae0',
    reserved: '#e0d6fa',
    error: '#ffcdc1',
    available: '#d7eaff',
    unreachable: '#e5e9ed',
    unknown: '#f2f4f5',
  }
  const mode = filter('All resources', ['Claimed', 'Errors', 'Unclaimed'], refresh)
  mode.value = rows.some((r) => r.claimed) ? 'Claimed' : ''
  const kind = filter(
    'All types',
    [...new Set(rows.map((r) => r.kind))].sort((a, b) => a.localeCompare(b)),
    refresh,
  )
  function refresh() {
    const found = rows.filter(
      (r) =>
        matches(
          r.name +
            ' ' +
            r.kind +
            ' ' +
            r.cells.flatMap((c) => c.grants.map((g) => g.owner)).join(' '),
        ) &&
        (!kind.value || kind.value === r.kind) &&
        (!mode.value ||
          (mode.value === 'Errors'
            ? r.cells.some((c) => c.state === 'error')
            : r.claimed === (mode.value === 'Claimed'))),
    )
    count(found.length, rows.length, 'resources')
    canvas.replaceChildren()
    const table = add(canvas, 'table'),
      head = add(add(table, 'thead'), 'tr')
    for (const c of ['Resource', ...columns]) add(head, 'th', c)
    const body = add(table, 'tbody')
    for (const r of found) {
      const row = add(body, 'tr')
      row.tabIndex = 0
      const title = add(row, 'td', r.name)
      add(title, 'small', '  ' + r.kind)
      for (const c of r.cells)
        add(add(row, 'td'), 'span', c.state).style.background = colors[c.state]
      function select() {
        body.querySelector('.active')?.classList.remove('active')
        row.classList.add('active')
        describe(r.name)
        field('Resource type', r.kind)
        r.cells.forEach((c, i) => {
          field(columns[i], c.state)
          problems(c.diagnostics, diagnostics)
          for (const g of c.grants) grant(g)
        })
      }
      row.onclick = select
      row.onfocus = select
      if (body.children.length === 1) select()
    }
    if (!found.length) describe('No matching resources')
  }
  search.placeholder = 'Find a resource or owner'
  search.oninput = refresh
  refresh()
  legend(colors)
}

export function render(report) {
  const { chip, view, stage, diagnostics, data } = report
  const title = { clocks: 'Clock tree', pinout: 'Package pinout', resources: 'Resource ownership' }[
    view
  ]
  $('h1').textContent = title
  document.title = title + ' · ' + (chip || 'Consortium')
  $('#chip').textContent = chip?.toUpperCase() || 'Manifest'
  $('#stage').textContent = stage
  const alerts = $('#alerts')
  if (diagnostics.length) {
    const details = add(alerts, 'details')
    const errors = diagnostics.filter((d) => d.level === 'error').length
    details.open = errors > 0
    add(details, 'summary', diagnostics.length + ' diagnostics · ' + errors + ' errors')
    for (const d of diagnostics) {
      const p = add(details, 'p', d.code + ' · ' + d.message)
      for (const l of d.labels)
        add(p, 'code', '\n' + (pathLabel(l.path) || l.file || '') + ' ' + l.message)
      if (d.help) add(p, 'div', d.help)
    }
  }
  if (!data) {
    add(canvas, 'p', 'No graph is available. Check the manifest diagnostics.').className = 'empty'
    search.disabled = true
    return
  }
  ;({ clocks: clockTree, pinout, resources })[view](data, diagnostics)
}
const embedded = document.getElementById('data')
if (embedded) render(JSON.parse(embedded.textContent))
