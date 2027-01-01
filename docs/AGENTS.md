# Documentation

## User-Facing Docs (`docs/src/**/*.md` except `contributing/`)

Audience: end users with no technical background, using Cadmus.

### Tone

- Conversational and friendly.
- Active voice ("Copy the file", not "The file should be copied").
- No jargon:
  - "artifact" → "file" or "package"
  - "deploy" → "install" or "download"
  - "configure" → "set up"
  - "bundle" → "package"
  - "on-device" → "on your Kobo" or "wirelessly"

### Admonitions

```markdown
> [!NOTE]
> General information or additional context.

> [!TIP]
> A helpful suggestion or best practice.

> [!IMPORTANT]
> Key information that shouldn't be missed.

> [!WARNING]
> Critical information that highlights a potential risk.

> [!CAUTION]
> Information about potential issues that require caution.
```

The site renders these blockquotes as callouts.

## Contributor Docs (`docs/src/contributing/**/*.md`)

Audience: developers and contributors. Technical terminology is appropriate.

### What belongs in contributor docs

Write down what the code cannot show: how to set things up, workflows, how
parts work together, and why a design was chosen.

- **Do not explain code.** What a type, function or module does, how long it
  lives and what must stay true belongs in rustdoc, next to the code. Link to it
  (see [API doc links](#api-doc-links)).
- **Do not copy lists from the source**, such as RPCs, messages, services,
  tables or fields. Link to the source, or embed it with `{{#include}}` inside
  `<details>`.
- Before adding a paragraph, ask whether a code change could make it wrong
  without anyone noticing. If so, it belongs in the code.

### Translations

Contributor pages are not translated. `docs/src/contributing/**` and
`docs/src/investigations/**` have no templates or PO files. User-facing pages
are extracted into per-page POT templates under `docs/po/templates/**` and
translated in per-page PO files under `docs/po/<locale>/**`. Run
`cd website && bun run translations:extract` after editing a user-facing page;
it writes POT templates only and never creates, rewrites or deletes POs. CI
runs `bun run translations:check` and fails when a template is stale or a PO is
orphaned. When text moves to another page, copy its translations to that page's
PO; when a page is renamed, move its PO. Any PO without a matching English page
fails extraction, check and generation, naming the file and its translation
count; extraction fails before writing anything. A page with no PO is published
in English for that locale and generation logs it. The build generates
translated Markdown into the gitignored `docs/i18n/` directory; untranslated
strings show English in place. The sync is two-way: a push to `main` or `master` uploads existing
translation files when translation files changed, then uploads English sources
and downloads translations, so a hand edit merged in a PR reaches Crowdin after
merge. See [`docs/REVIEW.md`](REVIEW.md).

## devenv.nix Documentation Sync

When modifying `devenv.nix`, update docs per the devenv section in
[`docs/REVIEW.md`](REVIEW.md).

## Formatting

- Format and lint Markdown with **rumdl** (via `treefmt`); see `.rumdl.toml`.
- Biome ignores Markdown (`biome.json`), so rumdl owns it and Markdown list
  nesting is preserved.

## API doc links

Cargo-generated API pages are not present in the source tree. `cadmuscli docs`
generates them under `target/doc/` and links them into the export. They are
served at `/{locale}/api/cadmus_core/`.

When linking to rustdoc pages from Markdown under `docs/src/`, use absolute
HTML anchors — not relative Markdown links:

```html
<a href="/api/cadmus_core/settings/struct.Settings.html">`Settings`</a>
```

Do **not** use relative paths such as
`[Settings](../../api/cadmus_core/settings/struct.Settings.html)`. rumdl rule
MD057 validates relative links against the source filesystem. Cargo-doc output
is absent there; the docs build generates it under `target/doc/` and links it
into `website/public/_shared/api/`, not `docs/api/`.

Absolute `/api/...` paths are site routes; rumdl skips them by default. Inline
HTML is allowed because MD033 is disabled globally in `.rumdl.toml`.

Do **not** embed a locale prefix (e.g. `en/`) in Markdown links. Two mechanisms
route them:

1. **Direct URL access** — `website/public/_redirects` splat rules redirect
   deep unprefixed paths to `/en/api/...` on Cloudflare Workers. The export
   also keeps a static copy under `/_shared/api/`.
2. **In-guide clicks** —
   [`website/lib/guide/markdown.ts`](../website/lib/guide/markdown.ts) rewrites
   `/api/...` links to `/{locale}/api/...` while it builds the guide and its
   search and EPUB data.

Examples in contributor docs:

- `docs/src/contributing/runtime-migrations.md`
- `docs/src/contributing/sqlite-sqlx.md`
- `docs/src/contributing/database.md`
