import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { defineConfig, type Plugin } from 'vite-plus'

import { site } from './src/content/site.ts'
import type { PackageData } from './src/render/package-map.ts'
import { renderBody, renderHead, type Sources } from './src/render/page.ts'

const snippetsDir = fileURLToPath(new URL('./src/snippets/', import.meta.url))
const packagesDir = fileURLToPath(
  new URL('../../crates/consortium-data/database/packages/', import.meta.url),
)

const sources: Sources = {
  snippet: (file) => readFileSync(snippetsDir + file, 'utf8'),
  package: (ballMap, coordinates) => {
    const { balls } = JSON.parse(
      readFileSync(`${packagesDir}ball-maps/${ballMap}.json`, 'utf8'),
    ) as Pick<PackageData, 'balls'>
    const { xy_um: xy } = JSON.parse(
      readFileSync(`${packagesDir}coordinates/${coordinates}.json`, 'utf8'),
    ) as { xy_um: PackageData['xy'] }
    return { balls, xy }
  },
}

/**
 * Renders `src/content/site.ts`, `src/snippets/*` and the package drawing into
 * index.html, so the built page is static HTML. Snippets are read on every request in dev; edits
 * to the content or renderer modules restart the dev server.
 */
function prerender(): Plugin {
  return {
    name: 'landing-prerender',
    configureServer(server) {
      server.watcher.add(snippetsDir)
      server.watcher.on('change', (file) => {
        if (file.startsWith(snippetsDir)) server.ws.send({ type: 'full-reload' })
      })
    },
    transformIndexHtml(html) {
      return html
        .replace('<!-- landing:head -->', renderHead(site))
        .replace('<!-- landing:body -->', renderBody(site, sources))
    },
  }
}

export default defineConfig({
  plugins: [prerender()],
})
