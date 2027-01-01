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

- **Landing**: `/{locale}/` (for example `/en/`, `/fr/`), with the device demo
- **User guide**: `/{locale}/guide/` (rendered from `docs/src`)
- **Changelog**: `/{locale}/guide/changelog/` (built from the root
  `CHANGELOG.md`)
- **API explorer**: `/{locale}/api-explorer/`
- **Rust API**: `/{locale}/api/cadmus_core/` (cargo doc)
- **Storybook**: `/{locale}/storybook/`

On the hosted site, `/{locale}/companion/` redirects to the guide's Companion
page at `/{locale}/guide/companion/`. On an e-reader the same path serves
Companion, and the e-reader also sends `/{locale}/` and `/{locale}/index.html`
to Companion. The e-reader applies the same `_redirects` file, but serves a
page that exists first, and leaves out a redirect whose target it does not
have.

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
devenv up website       # landing page, guide, API explorer and Companion
devenv up storybook     # component gallery
devenv up docs-preview  # the full site, served like production
devenv up               # website, storybook and the observability stack
```

`docs-preview` builds the site before it serves it, so start it again to see
later changes. The shell banner and `cadmus-process-status` print the URLs. See
[Docs site processes](../devenv-setup.md#docs-site-processes) for the ports and
for running a process in the background.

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
blocks. For example, the landing page assembles `DeviceDemo`, `Cadmus`, action
buttons, `DocGrid`, and `SiteFooter` from their own components rather than
inlining markup.

Preview components locally with `devenv up storybook`.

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
