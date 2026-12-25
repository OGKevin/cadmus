---
name: docs
description: Build or preview the Cadmus documentation website (EPUB + cargo doc + Storybook + Next.js). Use this when asked to build, preview, or update the documentation site.
---

Always use `cadmuscli docs` to build documentation in this project.

## Basic usage

```sh
# Build the complete documentation website
cadmuscli docs

# Build only the embedded EPUB (skips the website build)
cadmuscli docs --epub-only
```

## Output

The final website is written to `website/out/`. The English EPUB is written to
`docs/book/epub/Cadmus Documentation.epub` by both commands.

Build the static export and serve it the same way CI deploys it:

```sh
devenv up docs-preview
```

This runs `cadmuscli docs` and then `wrangler dev` (`wrangler.toml` serves
`website/out` as Workers Static Assets; do not use `wrangler pages dev`). To
serve an existing `website/out` without a rebuild, run `wrangler dev`.

For quick editing, run `cd website && bun run dev`; the `predev` hook regenerates
locales, translated guide Markdown from the PO files, and the search index, and
the guide is served under `/{locale}/guide/`.

## Prerequisites

Use the devenv shell. `cadmuscli docs` needs `cargo`, `git`, Bun, the website
dependencies (devenv task `website:install`), the pinned Translate Toolkit
(a devenv package), and the root dependencies. Run
`bun install --frozen-lockfile` at the repository root to install
`@mermaid-js/mermaid-cli` and Chrome headless shell for Mermaid PNGs and the
EPUB. `bunfig.toml` refuses packages younger than 7 days, matching Renovate.
`wrangler` is needed only for `wrangler dev`.

Markdown sources live in `docs/src`; `docs/src/navigation.json` sets page order.
Per-page POT templates live under `docs/po/templates/` and per-page PO
translations under `docs/po/<locale>/`. The build generates translated Markdown
into the gitignored `docs/i18n/{locale}/`; the Crowdin workflow updates the PO
files. After editing a user-facing English page run
`cd website && bun run translations:extract`. See
`docs/src/contributing/website/` for the editing and review workflow.
