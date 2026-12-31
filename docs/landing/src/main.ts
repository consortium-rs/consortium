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
  root.dataset.theme = root.dataset.theme === 'dark' ? 'light' : 'dark'
  try {
    localStorage.setItem('theme', root.dataset.theme)
  } catch {
    // Storage can be unavailable (private mode); the toggle still works.
  }
  syncLabel()
})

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

// Package drawing: name the ball under the pointer in the caption.
const drawing = document.querySelector<SVGElement>('.package')
const readout = document.querySelector<HTMLElement>('[data-readout]')
if (drawing && readout) {
  const caption = readout.textContent
  drawing.addEventListener('pointerover', (e) => {
    const ball = e.target instanceof Element ? e.target.closest('[data-ball]') : null
    readout.textContent = ball?.getAttribute('data-ball') ?? caption
  })
  drawing.addEventListener('pointerleave', () => {
    readout.textContent = caption
  })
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
