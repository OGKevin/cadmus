# Device demo

`website/components/device-demo/` imitates Cadmus in React for the landing
page. Keep each part aligned with the Cadmus source it follows:

| Part of the demo                  | Cadmus source                                                                       |
| --------------------------------- | ----------------------------------------------------------------------------------- |
| Library rows and bars             | `crates/core/src/view/home/`                                                        |
| Sort title and page label wording | `crates/core/i18n/en-GB/cadmus_core.ftl`, `crates/core/src/view/page_label.rs`      |
| Reader bars and chapter jumps     | `go_to_chapter` in `crates/core/src/view/reader/mod.rs`                             |
| Button hold behaviour             | Held page-button handling in `crates/core/src/view/reader/mod.rs`                   |
| Library and bar fonts             | `Fonts::_load` in `crates/core/src/font/mod.rs`                                     |
| Book text font and alignment      | `DEFAULT_FONT_FAMILY` and `DEFAULT_TEXT_ALIGN` in `crates/core/src/settings/mod.rs` |
| Icons                             | `icons/`                                                                            |

The font subsets in `website/components/device-demo/fonts/` come from the
repository's `fonts/` directory. Subset them with this command, run from the
repository root once per file (`NotoSans-Regular`, `NotoSans-Bold`,
`NotoSerif-Regular`, `NotoSerif-Italic`, `Libron-Regular`):

```bash
uvx --from 'fonttools[woff]' pyftsubset fonts/Libron-Regular.ttf \
  --unicodes='U+0020-007E,U+00A0-017F,U+2010-2015,U+2018-201E,U+2020-2022,U+2026,U+202F,U+2032-2033,U+2039-203A,U+20AC,U+2212' \
  --layout-features='*' --name-IDs='*' --flavor=woff2 \
  --output-file=website/components/device-demo/fonts/Libron-Regular.woff2
```

A language outside the Latin range needs a wider `--unicodes` list.

`fonts.test.mts` fails when `DEFAULT_FONT_FAMILY` changes and the demo still
uses the old font. To fix it, subset the new font, point `reader` in `fonts.ts`
at it, delete the old file, and check that every page of every book in
`library.ts` still fits on the screen.
