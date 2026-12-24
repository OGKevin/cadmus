# Website

Cadmus ships one static site for the landing page, the user guide, the API
explorer, the Rust API docs, and the Storybook component gallery. The site is
built by `cadmuscli docs` and written to `website/out/`.

The guide pages are plain Markdown in `docs/src`. The website reads them and
`docs/src/navigation.json` at build time with the loader in
`website/lib/guide/`.
For editing the guide itself, see [User guide](user-guide.md). For translations
see [Translations](../translations/index.md).

## Site structure

Entry points are locale-first (see
[`website/i18n/routing.ts`](https://github.com/ogkevin/cadmus/blob/master/website/i18n/routing.ts)
and
[`website/lib/doc-hrefs.ts`](https://github.com/ogkevin/cadmus/blob/master/website/lib/doc-hrefs.ts)):

- **Landing**: `/{locale}/` (for example `/en/`, `/fr/`)
- **User guide**: `/{locale}/guide/` (rendered from `docs/src`)
- **Changelog**: `/{locale}/guide/changelog/` (built from the root
  `CHANGELOG.md`)
- **API explorer**: `/{locale}/api-explorer/`
- **Rust API**: `/{locale}/api/cadmus_core/` (cargo doc)
- **Storybook**: `/{locale}/storybook/`

The Rust API and Storybook are deployed once under `/_shared/` and served at
`/{locale}/api/*` and `/{locale}/storybook/*` through `200` proxy rules in the
generated `_redirects`. Directory URLs keep the locale prefix. Page URLs ending
in `.html` (rustdoc pages, Storybook's `iframe.html`) are redirected by
Cloudflare to extensionless `/_shared/...` URLs, so deep links end up there
rather than under `/{locale}/`. Bare `/{locale}/api` and `/{locale}/api/`
redirect to the `cadmus_core` crate index, because rustdoc has no index page at
its root.

The guide loader rewrites relative Markdown links and `/api/...` links for the
current locale when it builds a page. There is no client-side link rewriter.

Old guide URLs (`...html`, `.../index.html`, `print.html`, `toc.html`, and
`CHANGELOG.html`) redirect to the current pages. Workers Static Assets already
redirects most `...html` URLs by adding a trailing slash, so
[`website/public/_redirects`](https://github.com/ogkevin/cadmus/blob/master/website/public/_redirects)
only needs rules for the aliases and for locale-less paths. The device server
applies the same rules without a generated map.

### Deployed URLs

- **Production (Cloudflare Workers)**: <https://cadmus.ogkevin.nl/>
- **PR previews**: `https://pr-{NUMBER}.cadmus.ogkevin.nl` (pull requests whose
  head is this repository; fork PRs still build with no preview deploy)
- **GitHub Pages**: <https://ogkevin.github.io/cadmus/> redirects to
  `https://cadmus.ogkevin.nl/` (path after `/cadmus` is preserved)

Legacy paths `/guide`, `/guide/`, `/api/`, and `/storybook` (with or without a
trailing slash) redirect to `/en/...` through
[`website/public/_redirects`](https://github.com/ogkevin/cadmus/blob/master/website/public/_redirects),
including splat rules for deep `/api/*` and `/storybook/*` paths.

## Local development

```bash
devenv shell
cadmuscli docs             # full static site -> website/out/
cadmuscli docs --epub-only # EPUB only -> docs/book/epub/Cadmus Documentation.epub
cadmus-docs-serve          # Next.js dev server through `devenv up website`
cadmus-storybook           # Storybook through `devenv up storybook`
```

The dev servers are supervised devenv processes with allocated ports: website
at 3001 and Storybook at 6006. Read the resolved URLs from `$WEBSITE_URL` and
`$STORYBOOK_URL` (also printed by the shell banner and `cadmus-process-status`)
— a taken port moves the server.

**Full-site preview** (matches CI):

```bash
cadmuscli docs
wrangler dev              # Workers Static Assets, same as production
# or: cadmus-docs-preview
```

**Supervised** (inside devenv): `devenv up` starts the website and Storybook on
allocated ports.

**Fast iteration** (without devenv supervision; each command prints the URL it
binds):

- Website UI and guide: `cd website && bun run dev`
- Storybook: `cd website && bun run storybook`
- Search index and link check: `cd website && bun scripts/build-docs-search.mjs`

Run `cadmuscli docs` before `wrangler dev` or `cadmus-docs-preview`. The full
export includes the Rust API, Storybook, the search index, redirects, and the
guide diagrams.

Inside devenv, prefer `cadmus-docs-serve` and `cadmus-storybook`. The supervised
processes wait for `website:install`, start on allocated ports (so they can run
alongside Grafana on 3000), and generate the website locales first — as does a
bare `bun run dev`, through its `predev` hook.

Prerequisites: devenv provides `cargo`, `git`, Bun, and the pinned Translate
Toolkit used for guide PO translations. Bun is the only JS runtime needed, and
`.bun-version` at the repository root holds the version. The `website:install`
devenv task handles website dependencies. Run `bun install --frozen-lockfile` at
the repository root to install the Mermaid CLI and Chrome headless shell used
for guide diagrams and the EPUB; the root `postinstall` script downloads Chrome.
`bunfig.toml` refuses packages younger than 7 days, matching Renovate.

### Guide assets, diagrams, and search

- `website/scripts/copy-guide-assets.mjs` copies non-Markdown files from
  `docs/src` to `website/public/_shared/guide-assets/`.
- `website/scripts/build-guide-diagrams.mjs` renders every light and dark
  Mermaid diagram to PNG in `website/public/_shared/guide-diagrams/`. The site
  uses the PNGs when JavaScript is off, and the EPUB embeds them. The renderer
  uses `@mermaid-js/mermaid-cli` from the root `package.json` and a local Chrome
  headless shell or system Chromium.
- `website/scripts/build-docs-search.mjs` builds
  `website/public/_shared/docs-search.json` for every locale. It reads every
  guide page, so it also fails on a missing include or a broken internal page or
  heading link.

The `predev` and `prebuild` hooks run the scripts each development or
production build needs. `bun run dev` handles the guide through the Next.js dev
server; open `/{locale}/guide/`.

### Companion dev proxy

`bun run dev` starts `scripts/companion-dev-proxy.mjs` on a random `127.0.0.1`
port and passes its origin to the Next dev server as `COMPANION_PROXY_ORIGIN`;
`next.config.ts` rewrites to that origin and refuses to start without it. Next
itself binds `127.0.0.1` unless you pass `-H` or `--hostname`. Start the dev
server through `bun run dev`, not a bare `next dev`, or the rewrites have no
origin. The proxy forwards only the RPCs the Companion page uses and refuses
anything else loudly: an unknown procedure logs the expected list and answers
404, and a request whose `content-type` does not match the procedure (JSON for
unary calls, `application/connect+json` for the server-streaming
`Status/Watch`, `FileOps/GetFile`, `Logs/Summarize`, and `Logs/Download`) logs
the expected type and answers 415. The proxy streams those server-streaming
responses to the browser instead of buffering them. A mismatch here means the
website and the proto contract drifted apart, not a transient failure.

The proxy finds Companion by probing `cadmus` process listeners on Linux, and by
`lsof` listeners on macOS. A wildcard bind wins (the emulator with Companion
opened from the menu), otherwise it probes each loopback listener with an
unauthenticated `cadmus.api.internal.v1.Placeholder/Ping`. Only the internal
listener registers that RPC, so the listener that does not answer it is
Companion and is never the open internal API. Auth answers cannot do this job:
debug builds accept any bearer, so both listeners would look identical. With no
matching listener the proxy reports `{"companion":"down"}` instead of
forwarding to the wrong surface.

Set `COMPANION_API_PORT` to skip discovery and use that port directly. Other
platforms fail at startup and name this variable.

## Editing website content

### Components and Storybook

Build the website from **small, reusable components** — one concern per
component under `website/components/`. Each component should have a matching
Storybook story (`index.stories.tsx` next to `index.tsx`) so it can be developed
and reviewed in isolation.

Pages (`website/components/pages/`) and larger components compose these building
blocks. For example, the landing page assembles `Cadmus`, action buttons,
`DocGrid`, and `SiteFooter` from their own components rather than inlining
markup.

Preview components locally:

```bash
cadmus-storybook                  # devenv process, port 6006 base ($STORYBOOK_URL)
cd website && bun run storybook   # without devenv: http://localhost:6006
```

Run `cd website && bun run lint` before opening a PR. See [Storybook
tests](storybook-tests.md) for the Storybook smoke, interaction, and visual test
suite.

### Translatable UI text

**Every user-visible string** in a website component must be translatable. Do
not hard-code copy in JSX.

1. Add the English string to
   [`website/messages/en.json`](https://github.com/ogkevin/cadmus/blob/master/website/messages/en.json)
   (group keys by component or section).
2. Read it in the component with [next-intl](https://next-intl.dev):
   `useTranslations("section")` and `t("key")`.
3. Other locales are filled in on Crowdin — prefer not to hand-edit
   `website/messages/<lang>.json`. If a hand edit is merged, the next push to
   `main` or `master` uploads it to Crowdin with the other translation files.

See [Translations](../translations/index.md) for the Crowdin workflow and
[Translations — for developers](../translations/developers.md) for adding
website strings.

| What you change  | Where                                 | Follow-up                                |
| ---------------- | ------------------------------------- | ---------------------------------------- |
| UI copy          | `website/messages/en.json`            | [Translations](../translations/index.md) |
| Guide page       | `docs/src/**/*.md`, `navigation.json` | [User guide](user-guide.md)              |
| Component markup | `website/components/**`               | `index.stories.tsx`, `bun run lint`      |
| Page layout      | `website/components/pages/**`         | Compose existing components              |

## Build pipeline

`cadmuscli docs` (see
[`xtask/src/tasks/docs.rs`](https://github.com/ogkevin/cadmus/blob/master/xtask/src/tasks/docs.rs))
runs:

1. Remove stale guide links left by earlier builds
2. Build the English EPUB (`docs/book/epub/Cadmus Documentation.epub`) with
   `website/scripts/build-epub.mjs`
3. Stop here when `--epub-only` is passed
4. Generate `cargo doc` → `target/doc/` and inject the git version into API HTML
5. Write `website/public/_shared/locales.json` and `openapi.json`
6. Run `bun run prepare:site` (version, locales, guide assets, redirects,
   search index and diagram PNGs)
7. Build Storybook → `website/storybook-static/`
8. Link API and Storybook into `website/public/{locale}/` and `_shared/`
9. Run `next build` (static export) → `website/out/`
10. Deduplicate shared API and Storybook trees, then validate the export: one
    copy in `website/out/_shared/`, no locale or top-level copies, `200` proxy
    rules in `website/out/_redirects`, and every generated guide page present

The guide pages, search index, redirect map, and diagrams are part of the same
Next.js export under `/{locale}/guide/`.

## CI and deployment

[`.github/workflows/cadmus-docs.yml`](https://github.com/ogkevin/cadmus/blob/master/.github/workflows/cadmus-docs.yml)
builds and deploys the site:

- Triggers on changes to `docs/**`, `website/**`, `CHANGELOG.md`,
  `build-scripts/**/*.md`, `contrib/Settings-sample.toml`,
  `crates/core/tests/encryption_examples/**`, `crates/**/*.rs`, `proto/**`,
  the doc-tools/proto-tools/cadmuscli/submodule actions, `.github/wrangler/**`,
  `wrangler.toml`, `package.json`, `bun.lock`, `.bun-version`, `bunfig.toml`, and
  the workflow file
- `cadmuscli docs` → artifact `website/out`
- Production: `wrangler deploy` (Workers Static Assets from `wrangler.toml`,
  with Workers Logs and traces enabled; the custom domain `cadmus.ogkevin.nl` is
  configured in `wrangler.toml`)
- PR previews: `wrangler preview --name pr-{NUMBER}` when the pull request head
  is this repository, served at `https://pr-{NUMBER}.cadmus.ogkevin.nl` with
  `X-Robots-Tag: noindex` (fork PRs still build; no preview deploy)
- Closed PR cleanup:
  [`.github/workflows/cadmus-docs-preview-cleanup.yml`](https://github.com/ogkevin/cadmus/blob/master/.github/workflows/cadmus-docs-preview-cleanup.yml)
  deletes the preview when the pull request closes
- Wrangler is pinned in `.github/wrangler/package.json`, shared by the deploy and
  cleanup jobs and updated by Renovate
- GitHub Pages:
  [`.github/workflows/cadmus-docs-gh-pages-redirect.yml`](https://github.com/ogkevin/cadmus/blob/master/.github/workflows/cadmus-docs-gh-pages-redirect.yml)
  deploys `.github/gh-pages-redirect/` so `ogkevin.github.io/cadmus` bookmarks
  reach `https://cadmus.ogkevin.nl/`. Fork repositories skip that deploy.

`CLOUDFLARE_API_TOKEN` must allow **Workers Scripts:Edit** on the account and
**Workers Routes:Edit** on the `ogkevin.nl` zone (start from the Cloudflare token
template **Edit Cloudflare Workers** and scope it to that zone), because
`wrangler deploy` manages the custom domain route. A Pages-only token will fail
`wrangler deploy`. `CLOUDFLARE_ACCOUNT_ID` is unchanged.

## Reviewing changes

When you open a pull request that modifies website or documentation files, a
preview deployment is created automatically when the pull request head is this
repository. The PR environment `cloudflare-workers-preview` links the stable
preview URL `https://pr-{NUMBER}.cadmus.ogkevin.nl`, which always serves the
latest push and is removed when the pull request closes.
