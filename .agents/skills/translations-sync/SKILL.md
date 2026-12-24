---
name: translations-sync
description: Regenerate per-page gettext POT templates after modifying English user-facing documentation. Use when docs/src/**/*.md files outside contributing/ and investigations/ are changed. Skip when only docs/src/contributing/** or docs/src/investigations/** changes.
---

# Regenerate Guide Translation Templates

Run after modifying English **user-facing** documentation
(`docs/src/**/*.md` outside `docs/src/contributing/` and
`docs/src/investigations/`).

Contributor docs and investigations have no POT or PO files, so they do not
require a template update.

## Command

```bash
cd website
bun run translations:extract
```

This regenerates `docs/po/templates/<page>.pot` in document order and never
creates, rewrites or deletes a PO file. Any PO without a matching English page
fails extraction (and check and generation), naming the file and its
translation count; extraction fails before writing anything. A new page with
no PO is published in English for that locale and generation logs it. It uses
the pinned Translate Toolkit, which is on `PATH` in every devenv shell;
outside devenv run `bash website/scripts/install-translate-toolkit.sh` first.

`docs/i18n/**` is generated Markdown and is gitignored; never commit it.

## Verify

```bash
cd website
bun run translations:check
```

CI runs the same check and fails when a POT template is missing, outdated, or
orphaned, or when a PO has no matching English page. Commit the changed
`docs/po/templates/**` files alongside the documentation edits; PO changes come
from Crowdin.
