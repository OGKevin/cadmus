# Documentation — Review Checklists

## Pages and translations

User-facing pages (`docs/src/**/*.md` outside `contributing/` and
`investigations/`) are translated with gettext PO files. One POT template per
page lives under `docs/po/templates/`, mirroring `docs/src`, and one PO file per
page and language lives under `docs/po/<locale>/`. Crowdin exchanges those POT
and PO files; `docs/i18n/<locale>/` is generated at build time from the POs and
is gitignored.

Contributor pages, ADRs, and investigations are English only and have no
templates or POs. English edits must regenerate the POT templates with
`cd website && bun run translations:extract`; extraction writes POT templates
only and never creates, rewrites or deletes POs. CI runs
`bun run translations:check` and fails when a template is out of date or a PO
is orphaned. Changed or untranslated strings show English in place, so an
English edit does not hide the rest of a page. A page with no PO is published
in English for that locale and generation logs it. When text moves to another
page, copy its translations to that page's PO; when a page is renamed, move its
PO. Any PO without a matching English page fails extraction, check and
generation, naming the file and its translation count; extraction fails before
writing anything. Prefer editing translations on
Crowdin rather than `docs/po/<locale>/**` by hand, but the sync is two-way: a
push to `main` or `master` uploads existing translation files only when that
push changes a translation file, then uploads English sources and downloads
translations.

### Checklist

- [ ] New user-facing pages are listed in `docs/src/navigation.json`.
- [ ] New explicit navigation labels are keys under `guide.pageLabels` in
      `website/messages/en.json`.
- [ ] Contributor pages stay under `docs/src/contributing/**` and are not sent
      for translation.
- [ ] Contributor pages do not explain code or copy lists from it; see
      [`docs/AGENTS.md`](AGENTS.md).
- [ ] English edits update `docs/po/templates/**` with
      `bun run translations:extract` and commit the changed templates.
- [ ] New user-facing pages without POs render English until Crowdin adds
      them; `bun run translations:extract` never creates or rewrites POs.
- [ ] Hand edits to translation files merged in the PR are expected to reach
      Crowdin on the push to `main` or `master`.
- [ ] Callout markers in a translation match the English string; the build
      fails with the page and string when one is dropped or changed.
- [ ] No generated `docs/i18n/**` files are committed or included in a PR.

## devenv.nix Sync

When `devenv.nix` changes, update `docs/src/contributing/devenv-setup.md`:

- **Available Commands** table — if scripts in `scripts = { ... }` change.
- **Available Tasks** table — if tasks change.
- **Platform Support** — if `isLinux`/`isDarwin` conditionals change.
- **Observability Stack** — if services/ports change.
- **Troubleshooting** — for known platform-specific issues.

### Checklist

- [ ] New scripts documented in "Available Commands" table.
- [ ] New tasks documented in "Available Tasks" table.
- [ ] Platform limitations documented in "Platform Support" section.
- [ ] New services/ports documented in "Observability Stack" section.
- [ ] Breaking changes noted in "Troubleshooting" section.

## Formatting

- [ ] Markdown formatted and linted with rumdl via treefmt (`.rumdl.toml`).
- [ ] Docs Markdown stays excluded from Biome (`biome.json`) so list nesting is
      preserved.
- [ ] Generated `docs/i18n/**` stays excluded from Markdown lint.
