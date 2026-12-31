# Consortium landing page

The static site for [csti.dev](https://csti.dev), built with Vite+ and deployed
to Cloudflare Pages from `dist/` (see `wrangler.toml`).

```bash
vp install          # from the repository root
cd docs/landing
vp dev              # live preview at http://localhost:5173
vp run build        # type-check and write dist/
vp preview          # serve dist/
```

## Editing content

| What                                          | Where                       |
| --------------------------------------------- | --------------------------- |
| Copy, board results, roadmap, nav, links      | `src/content/site.ts`       |
| Code samples, diagnostics and the log excerpt | `src/snippets/*`            |
| Content schema                                | `src/content/types.ts`      |
| Markup and layout                             | `src/render/page.ts`        |
| The package drawing in the hero               | `src/render/package-map.ts` |
| Styles and theme tokens                       | `src/styles.css`            |
| Theme toggle, tabs, ball readout              | `src/main.ts`               |

Text fields marked "rich" in `types.ts` accept `` `inline code` ``. Snippets are
plain files referenced by name from `site.ts`.

Indigo and squares mean Linux. Magenta and circles mean firmware. Keep both cues
when adding a figure, and do not use the two colors for anything else.

The hero draws the ball map in `crates/consortium-data/database/packages/`, so
build from a full checkout. The build fails if a listed pad is not on the package.

The page is rendered to static HTML at build time by the `landing-prerender`
plugin in `vite.config.ts`, so the shipped page needs no JavaScript to read.

Keep snippets in step with the crates: they mirror `examples` and the
current `Consortium.toml` schema (`docs/book/src/content/guide/manifest.md`).
When an API changes, update the snippet and any claim in `site.ts` with it.

The `check-*.txt` snippets are real `csti check` output. To refresh one, make the
same mistake in a copy of `examples/stm32mp25/melt-pot/Consortium.toml` and run
`csti check --emit resources` on it. Board results and timings come from the
[engineering logs](../book/src/dev/verification/log/index.md). Update `boards` in
`site.ts` when a newer run replaces them, and `roadmap` at each release.
