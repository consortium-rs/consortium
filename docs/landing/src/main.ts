import './styles.css'

// Theme toggle. The initial theme is set by an inline script in index.html.
const root = document.documentElement
const toggle = document.getElementById('theme-toggle')
const syncLabel = () => {
  const next = root.dataset.theme === 'light' ? 'dark' : 'light'
  toggle?.setAttribute('aria-label', `Switch to ${next} theme`)
  toggle?.setAttribute('title', `Switch to ${next} theme`)
}
syncLabel()
toggle?.addEventListener('click', () => {
  const theme = root.dataset.theme === 'dark' ? 'light' : 'dark'
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches
  // Cross-fade the whole page, where the browser can.
  if (still || !('startViewTransition' in document)) setTheme(theme)
  else document.startViewTransition(() => setTheme(theme))
})
const setTheme = (theme: string) => {
  root.dataset.theme = theme
  try {
    localStorage.setItem('theme', root.dataset.theme)
  } catch {
    // Storage can be unavailable (private mode); the toggle still works.
  }
  syncLabel()
}

// Tabs.
const STEPS: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }
for (const group of document.querySelectorAll<HTMLElement>('[data-tabs]')) {
  const tabs = [...group.querySelectorAll<HTMLButtonElement>('[role="tab"]')]
  const select = (index: number) => {
    tabs.forEach((tab, i) => {
      const active = i === index
      tab.setAttribute('aria-selected', String(active))
      tab.tabIndex = active ? 0 : -1
      const panel = document.getElementById(tab.getAttribute('aria-controls') ?? '')
      if (panel) panel.hidden = !active
    })
  }
  tabs.forEach((tab, i) => {
    tab.addEventListener('click', () => select(i))
    tab.addEventListener('keydown', (e) => {
      const step = STEPS[e.key]
      if (!step) return
      e.preventDefault()
      const next = (i + step + tabs.length) % tabs.length
      select(next)
      tabs[next]?.focus()
    })
  })
}

// Chip switch. The initial chip is set by an inline script in the head.
const options = [...document.querySelectorAll<HTMLInputElement>('.targets input')]
const showTarget = (id: string) => {
  root.dataset.target = id
  for (const option of options) option.checked = option.value === id
}
if (root.dataset.target) showTarget(root.dataset.target)
for (const option of options) {
  option.addEventListener('change', () => {
    // The versions differ in height, so keep the switch where the reader clicked it.
    const top = option.getBoundingClientRect().top
    showTarget(option.value)
    window.scrollBy({ top: option.getBoundingClientRect().top - top, behavior: 'instant' })
    const url = new URL(location.href)
    url.searchParams.set('chip', option.value)
    history.replaceState(null, '', url)
    try {
      localStorage.setItem('chip', option.value)
    } catch {
      // As above.
    }
  })
}

// Package drawings: name the ball under the pointer in the caption.
for (const figure of document.querySelectorAll<HTMLElement>('[data-package]')) {
  const drawing = figure.querySelector<SVGElement>('.package')
  const readout = figure.querySelector<HTMLElement>('[data-readout]')
  if (!drawing || !readout) continue
  const caption = readout.textContent
  drawing.addEventListener('pointerover', (e) => {
    const ball = e.target instanceof Element ? e.target.closest('[data-ball]') : null
    readout.textContent = ball?.getAttribute('data-ball') ?? caption
  })
  drawing.addEventListener('pointerleave', () => {
    readout.textContent = caption
  })
}

// Start the timeline at the latest release, with the end of the previous one in view.
const timeline = document.querySelector<HTMLElement>('.timeline')
const latest = timeline?.querySelector<HTMLElement>('.latest')
if (timeline && latest) {
  const offset = latest.getBoundingClientRect().left - timeline.getBoundingClientRect().left
  timeline.scrollLeft += offset - Math.min(96, timeline.clientWidth / 8)
}

// Copy buttons.
for (const button of document.querySelectorAll<HTMLButtonElement>('[data-copy]')) {
  button.addEventListener('click', () => {
    navigator.clipboard.writeText(button.dataset.copy ?? '').then(
      () => {
        button.textContent = 'Copied'
        setTimeout(() => (button.textContent = 'Copy'), 1500)
      },
      () => (button.textContent = 'Copy failed'),
    )
  })
}

// Close the compact menu after choosing a section.
const menu = document.querySelector<HTMLDetailsElement>('.menu')
menu?.addEventListener('click', (e) => {
  if (e.target instanceof HTMLAnchorElement) menu.open = false
})
