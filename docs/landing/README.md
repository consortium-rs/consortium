# Consortium landing page

The static site for [csti.dev](https://csti.dev), built with Vite+ and deployed
to Cloudflare Pages from `dist/` (see `wrangler.toml`).

Every push to `main` deploys this page and the book through
`.github/workflows/deploy-sites.yml`. It needs the repository secrets
`CLOUDFLARE_API_TOKEN` (permission: Cloudflare Pages, Edit) and `CLOUDFLARE_ACCOUNT_ID`.

```bash
vp install          # from the repository root
cd docs/landing
vp dev              # live preview at http://localhost:5173
vp run build        # type-check and write dist/
vp preview          # serve dist/
```

`public/404.html` makes Cloudflare Pages answer a missing file with a real 404. Without
it, Pages sends the home page instead, and a browser can cache that as a stylesheet
during a deploy.

## Editing content

| What                                          | Where                       |
| --------------------------------------------- | --------------------------- |
| Copy, board results, roadmap, nav, links      | `src/content/site.ts`       |
| Code samples, diagnostics and the log excerpt | `src/snippets/*`            |
| Content schema                                | `src/content/types.ts`      |
| Markup and layout                             | `src/render/page.ts`        |
| The package drawing in the hero               | `src/render/package-map.ts` |
| Styles and theme tokens                       | `src/styles.css`            |
| Theme and chip switches, tabs, ball readout   | `src/main.ts`               |

The example comes in three versions, one per board we test on: STM32MP257FAK3,
MIMX9352CVVXMAB and MIMX9596XVTXNAC. `targets` in `site.ts` describes each one, and
`src/snippets/<chip>/` holds its manifest, diagnostics and log. Keep the three equal:
write shared copy without a vendor name, and add a snippet to all three folders.
Every version is in the HTML and CSS shows the selected one. `?chip=mimx9352` links to
a version. Without JavaScript the page shows the first.

Text fields marked "rich" in `types.ts` accept `` `inline code` ``. Snippets are
plain files referenced by name from `site.ts`.

Blue and squares mean Linux. Pink and circles mean firmware. Keep both cues when adding
a figure, and do not use the two colors for anything else. Each section sets `--tone` to
one of the six colors of the layer diagram, never the same as its neighbor. Green also
means passed and red means an error. The layer diagram gives each block a hue, and
`--ink` and `--wash` set its text and background shade. Default contrast is soft, but
keep text at 4.5:1 or more. `prefers-contrast: more` and forced colors turn the page
black and white, so never let color alone carry a meaning.

The hero draws the ball map in `crates/consortium-data/database/packages/`, so
build from a full checkout. The build fails if a listed pad is not on the package.

The page is rendered to static HTML at build time by the `landing-prerender`
plugin in `vite.config.ts`, so the shipped page needs no JavaScript to read.

Keep snippets in step with the crates: they mirror `examples` and the
current `Consortium.toml` schema (`docs/book/src/content/guide/manifest.md`).
When an API changes, update the snippet and any claim in `site.ts` with it.

The `check-*.txt` snippets are real `csti check` output. To refresh one, copy that
chip's `manifest.toml` next to its `melt-pot` example, make the same mistake in the
copy and run `csti check --emit resources` on it. The unmodified manifest must pass.

The `host*.log` and `run-*.log` files are excerpts from board runs. Copy lines exactly,
mark gaps with `…` or say so in the note, and put a blank line between two runs. Board
results and timings come from the [engineering
logs](../book/src/dev/verification/log/index.md). Update `boards` in `site.ts` when a
newer run replaces them, and `roadmap` at each release.
