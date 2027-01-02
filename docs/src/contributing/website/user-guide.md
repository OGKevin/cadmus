# User guide

The Cadmus user guide is plain Markdown under
[`docs/`](https://github.com/ogkevin/cadmus/tree/master/docs). The website reads
`docs/src/**/*.md` and `docs/src/navigation.json` at build time and serves the
pages at `/{locale}/guide/` (see [Website](index.md)).

## Source layout

- **User-facing pages** — `docs/src/**/*.md` outside `contributing/` and
  `investigations/` (installation, settings, UI, library, troubleshooting, …).
  Listed in
  [`docs/src/navigation.json`](https://github.com/ogkevin/cadmus/blob/master/docs/src/navigation.json)
  and translated on Crowdin.
- **Contributor pages** — `docs/src/contributing/**`, including the ADRs in
  `contributing/adr/`. English only.
- **Investigations** — `docs/src/investigations/**`. English only.
- **Changelog** — the root `CHANGELOG.md`. The site builds it at
  `/{locale}/guide/changelog/` as the last User guide page. Do not add a
  changelog page under `docs/src`.

`navigation.json` lists the overview page and the four sections (`userGuide`,
`contributorGuide`, `architectureDecisions`, `investigations`) with the order
and nesting of their pages; the sidebar is built from it. A section's name is
translated under `guide.sections.<id>` in `website/messages/`. The first H1 in
a page supplies its title and, unless the page entry sets `label`, its sidebar
name. Set `label` only when a short sidebar name differs from the H1, such as
`"label": "overview"` for `index.md`. A navigation `label` is a key under
`guide.pageLabels` in `website/messages/en.json` with its English text there;
other locales translate that key, and a missing key fails the build. A path
such as `docs/src/reader/paged.md` becomes `/{locale}/guide/reader/paged/`;
`installation/index.md` becomes `/{locale}/guide/installation/`. A page not
listed in `navigation.json` is not part of the guide.

## Add or move a page

1. Add or move the Markdown file under `docs/src`. Keep the first H1.
2. Add or update its entry in `docs/src/navigation.json`, in the right section
   and order. An entry is a path string or an object with `page` and optional
   `label` and `children`; use `children` for nested pages.
3. Update links to and from the page. Relative links use the source `.md` path.
4. Add a hand-written redirect to
   [`website/public/_redirects`](https://github.com/ogkevin/cadmus/blob/master/website/public/_redirects)
   when you move a shipped page. The rule also works on the e-reader.
5. For a user-facing page, run `cd website && bun run translations:extract`
   to regenerate the POT templates only; it never creates or rewrites PO files.
   Commit the changed `docs/po/templates/**` files; do not commit
   `docs/i18n/**`. A new page without a PO is published in English until
   Crowdin adds one.

For user-facing pages, check the contribution notes in
[Translations — for developers](../translations/developers.md).

## Write a page

### Links

- Link to another guide page with a relative Markdown link to its `.md` path,
  optionally followed by a heading: `[Settings](../settings/index.md)` or
  `[Dictionaries](../settings/index.md#dictionaries)`. The loader rewrites the
  link for the current locale.
- Use the page's own heading anchors for links inside a page: `[Usage](#usage)`.
- A broken page link or a heading that does not exist fails the guide build. A
  relative link to an existing file outside `docs/src` becomes a GitHub link to
  that file; a missing target fails the build.
- Link to Rust API pages with an absolute HTML anchor:
  `<a href="/api/cadmus_core/settings/struct.Settings.html">Settings</a>`.
  Do not use a relative Markdown link to Rust API output; cargo doc is not in
  the source tree. The loader adds the current locale to `/api/...` links.
- Use relative paths for images and other files in `docs/src`. Those files are
  copied to `website/public/_shared/guide-assets/` and rewritten for each page.
- External links and absolute site paths other than `/api/...` are left alone.

### Includes

Write `{{#include` followed by the path relative to the current page, then
`}}`. Add line numbers before the closing braces to include a range:

```markdown
\{{#include ../../../../crates/core/tests/encryption_examples/secret_store.rs:3:}}
```

The range is inclusive: `path:3:10` includes lines 3 through 10. Omit the first
number to start at line 1, and omit the second to include to the end of the
file. Includes may appear inside a fenced code block.

Prefix a directive with a backslash, as above, to show `{{#include` literally
in the page; the loader removes the backslash. Without it, a missing file fails
the build.

A missing include or a circular include fails the build. A translated page must
keep the same include lines as its English source; otherwise the loader shows
the English page and logs a warning.

### Callouts

Use GitHub-style admonitions. The guide renders them as callouts:

```markdown
> [!NOTE]
> General information or additional context.

> [!WARNING]
> Critical information that highlights a potential risk.
```

Supported types are `NOTE`, `TIP`, `IMPORTANT`, `WARNING`, and `CAUTION`.

### Diagrams

Use a fenced `mermaid` block:

````markdown
```mermaid
flowchart LR
  a[Start] --> b[Done]
```
````

`website/scripts/build-guide-diagrams.mjs` renders each diagram to a light and
a dark PNG. The images keep the guide readable with JavaScript off and supply
the EPUB. Rendering uses `@mermaid-js/mermaid-cli` from the root `package.json`
and Chrome headless shell or system Chromium. Install the root dependencies
with `bun install --frozen-lockfile`; the root `postinstall` script installs Chrome. A diagram that
fails to render fails the build. `bunfig.toml` refuses packages younger than
7 days, matching Renovate.

Mermaid fences are code blocks. Code blocks are not extracted for translation,
so on a translated page every fence comes from the English source unchanged.

### Other Markdown

The loader supports `<details>` with `<summary>`, `<div align="center">`,
`<div class="screenshots">`, and HTML anchors to `/api/...` pages. Other raw
HTML is shown as text.

Wrap the screenshots of one workflow in a screenshots block. They show side by
side as numbered steps, in the order written, with the alt text as the caption.
A click opens a screenshot full screen. Keep the blank lines around each image:

```markdown
<div class="screenshots">

![Pick a Pull request](./screenshots/list.png)

![Confirm the Build](./screenshots/confirm.png)

</div>
```

## Preview locally

```bash
cd website && bun run dev              # guide at /en/guide/
cd website && bun scripts/build-docs-search.mjs
cadmuscli docs                         # full export in website/out/
cadmuscli docs --epub-only             # EPUB only
```

The `predev` hook builds the locale list, generates translated Markdown from
the guide POs, and builds the search index before `bun run dev`.
`build-docs-search.mjs` reads every page and fails on a missing include or a
broken page or heading link. Use `devenv up docs-preview` to preview the
complete export as CI builds it; see [Website](index.md).

## Build failures

The guide build stops on:

- a missing or circular include;
- a broken internal page link or heading link;
- a release-like `##` heading in `CHANGELOG.md` that the parser cannot read;
- a Mermaid diagram that does not render to PNG;
- an image the EPUB builder cannot resolve;
- a missing translation tool, a failed PO-to-Markdown conversion, or a missing
  generated translated page;
- a translation that drops or changes a callout marker, naming the page and
  English string.

A translated page with different include lines or headings is not a build
failure. The loader logs a warning and shows the English page. A broken link in
a translated page also shows the English page with a warning for that locale.

## Translations

Only user-facing pages are translated. Their source of truth is gettext PO
files: one POT template per page under `docs/po/templates/` and one PO file per
page and language under `docs/po/<locale>/`, mirroring `docs/src`. The build
runs `po2md` from the POs into the gitignored `docs/i18n/<locale>/` directory
before the website, search index, or tests read translations. Untranslated
paragraphs show English in place, and fuzzy entries are never published.

After an English edit, run `cd website && bun run translations:extract` to
update the templates. CI fails the pull request when a template is stale. The
edited string shows English until its translation is updated; code blocks
always come from the English page.

The Crowdin sync is two-way. On each push to `main` or `master`, the workflow
uploads English sources and downloads translations. It also uploads existing
translation files from the repository only when that push changed a translation
file (a guide PO, a non-English app Fluent file, or a non-English website
messages file). A hand edit to a translation file merged in a pull request
therefore reaches Crowdin after merge. Editing on Crowdin is still preferred
because newer translator work can overwrite hand edits. See
[Translations](../translations/index.md) and
[Translations — for developers](../translations/developers.md).

## Changelog and EPUB

The root `CHANGELOG.md` is the only changelog source. The site parses it at
build time, puts the page at `/{locale}/guide/changelog/`, and adds release
deep links to search. A `##` heading starts a release only when it carries a
version or comparison link and a release date. Other `##` headings keep their
text on the page.

`website/scripts/build-epub.mjs` builds the English EPUB from all four guide
sections and the changelog. It expands includes, converts callouts, replaces
Mermaid fences with PNG images, and writes a nested contents list. The output
path is `docs/book/epub/Cadmus Documentation.epub`, which `cadmus-core` embeds.
Both `cadmuscli docs` and `cadmuscli docs --epub-only` build it.
