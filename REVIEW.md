# Cadmus — Review Checklists

## Documentation freshness

When a PR changes or introduces user-facing or contributor-facing behavior,
docs under `docs/src/` must stay accurate. Docs-area detail (translations,
devenv, formatting) lives in [`docs/REVIEW.md`](docs/REVIEW.md). Crate-local
review pointers live in nested `REVIEW.md` files.

### Update existing docs

When a change alters already-documented behavior, update the matching pages
under `docs/src/`.

### Add new docs

When a PR introduces a new user-facing or contributor-facing surface (feature,
workflow, setting category, install path, CLI/dev command, subsystem):

- **User-facing** — add or extend page(s) under `docs/src/**` outside
  `contributing/` and `investigations/`, and list them in
  `docs/src/navigation.json`. Crowdin gets the English Markdown on the next
  push to `main` or `master`; see [`docs/REVIEW.md`](docs/REVIEW.md).
- **Contributor/dev** — add or extend page(s) under `docs/src/contributing/**`
  (and `navigation.json`) for what the code cannot show, such as setup,
  workflows and design reasons. Explanations of code go in rustdoc instead; see
  [`docs/AGENTS.md`](docs/AGENTS.md). No translation-file update is needed.
- Prefer extending an existing page when the change is a small addition to an
  existing topic. Add a new page when it is a distinct workflow users or
  contributors must discover.

### Skip only with justification

Internal-only refactors, invisible bug fixes, or pure test/CI churn with no
user or contributor surface may skip docs updates. Silence is not a
justification — say why in the PR.

## Website device demo

When a change alters the look or wording of the library (Home view), the
reader's top or bottom bar, the default reader font, the page-turn buttons or
their hold behaviour, the home page demo may need to match. Check that
`website/components/device-demo/` still matches Cadmus, and update it in the
same pull request or say why not.

- [ ] Checked the demo against the changed Cadmus view or wording.
- [ ] Updated the demo in this pull request, or explained why it stays as it is.

## Legacy view gate

- New or touched views are `Component`s. A PR that adds `impl View` needs `impl LegacyView`, which
  is deprecated, so reject it. The one exception is a new screen whose `impl View` only owns a
  `LegacyAdapter` and handles its outputs, with no layout or drawing of its own.
- A migrated view deletes its `impl View` and its `#[expect(deprecated)] impl LegacyView` marker in
  the same change. A leftover marker on a `Component` fails to compile (`E0119`).
- A stale `#[expect(deprecated)]` fails as `unfulfilled_lint_expectations`. Remove it.
- Guide: [`docs/src/contributing/ui.md`](docs/src/contributing/ui.md).

## DeepWiki Configuration (`.devin/wiki.json`)

Review `wiki.json` when a change introduces or removes a **significant system,
subsystem, or architectural concept** (new crate, new hardware target, new
document format, major subsystem rename/split/removal).

Bug fixes, refactors, and incremental feature work generally do not require an
update.

### Constraints

- Max 30 pages, 100 notes, 10 000 chars per note.
- Page titles must be unique and non-empty.

### Checklist

- [ ] Does any existing `purpose` field need updating?
- [ ] Does a new page need to be added (room within the 30-page limit)?
- [ ] Does `repo_notes` need updating?
- [ ] Are all page titles still unique?

## Feature Flag CI Matrix

When a PR adds a Cargo feature flag, verify:

- [ ] `xtask/src/tasks/util/matrix.rs` generates the intended combinations;
      features in scanned manifests are included automatically (`xtask/`,
      `thirdparty/`, and `target/` are not scanned).
- [ ] `cadmuscli ci matrix` succeeds and its `matrix` and `test-matrix` outputs
      contain, for each compatible device, an entry where the affected feature
      is the only non-device feature, plus relevant combinations.
- [ ] The generator's tests are updated: `scan_workspace_includes_runtime_features_on_ubuntu`
      asserts the total entry count, which changes only when the set of
      feature names changes (reusing an existing name in another crate does
      not); exclusion, device-feature, or validity-rule changes need matching
      test updates.
- [ ] Coverage is not limited to `--all-features`; `#[cfg(not(feature = "..."))]`
      paths need combinations that disable the feature.
