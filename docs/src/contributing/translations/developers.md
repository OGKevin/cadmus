# Translations — for developers

This page is for people who change English text or the translation setup.
Translators should use [Crowdin](https://crowdin.com/project/cadmus) or see
[Translations](index.md).

## Adding a UI string

1. Add the message to
   [`crates/core/i18n/en-GB/cadmus_core.ftl`](https://github.com/ogkevin/cadmus/blob/master/crates/core/i18n/en-GB/cadmus_core.ftl)
   (kebab-case IDs, sorted within sections; see
   [`crates/core/AGENTS.md`](https://github.com/ogkevin/cadmus/blob/master/crates/core/AGENTS.md)).
2. Use `fl!("message-id")` or `fl!("id", var = value)` for IDs known at
   compile time. For runtime IDs, use `fl_or!(id, "English fallback")`
   (`use cadmus_core::fl_or;`). The fallback covers IDs missing from every
   loaded locale; untranslated Crowdin keys still resolve through `en-GB`.
3. Do not hand-edit other locale FTL files; Crowdin supplies them.
4. Run `cargo check -p cadmus-core --features emulator` to validate literal
   message IDs.

## Changing a guide page

For a user-facing page (see [User guide](../website/user-guide.md)):

1. Edit the Markdown, keep the first H1, and for a new page add it to
   `docs/src/navigation.json`.
2. Regenerate the POT templates:

   ```bash
   cd website
   bun run translations:extract
   ```

   The tools are in devenv; outside devenv run
   `bash website/scripts/install-translate-toolkit.sh`. Extraction writes
   templates only and never touches PO files.
3. Commit the English Markdown and changed `docs/po/templates/**` files; commit
   PO changes only when translations change, and do not commit `docs/i18n/**`.

CI runs `cd website && bun run translations:check` and fails the pull request
when a template is missing, outdated, or orphaned, or when a PO has no matching
English page.

## Changing a website string

Update
[`website/messages/en.json`](https://github.com/ogkevin/cadmus/blob/master/website/messages/en.json)
only; Crowdin handles `website/messages/<lang>.json`.

## Previewing

```bash
cd website && bun run dev              # guide at /en/guide/
cadmuscli docs                         # full export in website/out/
cadmus-docs-preview                    # Workers preview of website/out
```

See [User guide](../website/user-guide.md) for build details.

## How it works

| What       | System         | Translation files                         | Crowdin source                 |
| ---------- | -------------- | ----------------------------------------- | ------------------------------ |
| Cadmus UI  | Fluent FTL     | `crates/core/i18n/<lang>/cadmus_core.ftl` | `crates/core/i18n/en-GB/*.ftl` |
| User guide | gettext PO     | `docs/po/<lang>/<path>.po`                | `docs/po/templates/<path>.pot` |
| Website    | next-intl JSON | `website/messages/<lang>.json`            | `website/messages/en.json`     |

```mermaid
flowchart LR
  sources[English sources] --> crowdin[Crowdin]
  translations[Translation files] --> crowdin
  crowdin --> action[GitHub Action] --> pr[l10n PR] --> branch[main or master]
```

[`crowdin.yml`](https://github.com/ogkevin/cadmus/blob/master/crowdin.yml)
maps the three English sources, and
[`.github/workflows/crowdin.yml`](https://github.com/ogkevin/cadmus/blob/master/.github/workflows/crowdin.yml)
syncs them:

- Every push to `main` or `master` uploads English sources and downloads
  translations.
- Existing translations are uploaded only when that push changed a translation
  file, so English-only pushes cannot overwrite newer Crowdin work.
- Downloads arrive as an `l10n/<branch>` pull request.
- Pull requests are a dry run, and forks skip the sync.

Code blocks are not extracted and always come from the English page; relative
links, images, and includes resolve from the English source path.

These fail the build:

- a dropped or changed callout marker (`[!NOTE]`, `[!WARNING]`, and so on);
- a missing translation tool;
- a failed PO-to-Markdown conversion or a PO that produces no output file.

These fall back to English:

- untranslated or fuzzy entries show English in place; fuzzy translations are
  never published;
- a page with no PO is published in English and logged;
- a translated page with different include lines or heading count, or a broken
  link, shows English with a warning.
