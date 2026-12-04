import { defineConfig } from 'vite-plus'

export default defineConfig({
  staged: {
    '*': 'vp check --fix',
  },
  fmt: {
    singleQuote: true,
    semi: false,
    sortImports: true,
    sortTailwindcss: true,
    sortPackageJson: true,
    ignorePatterns: ['submodules/**', '**/*.toml', '*.toml'],
  },
  lint: {
    // Bun-managed PocketJS projects outside the pnpm workspace: their deps are not
    // installed here, so type-aware lint cannot resolve their imports.
    ignorePatterns: ['submodules/**', 'examples/pocket-hmi/**', 'examples/melt-pot/*/hmi/**'],
    jsPlugins: [{ name: 'vite-plus', specifier: 'vite-plus/oxlint-plugin' }],
    rules: { 'vite-plus/prefer-vite-plus-imports': 'error' },
    options: { typeAware: true, typeCheck: true },
  },
})
