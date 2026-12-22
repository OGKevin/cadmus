import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import {
  normalizeTemplatePot,
  orphanedPoErrors,
  parsePo,
  validateCalloutMarkers,
} from "./guide-po.mjs";

const TEMPLATE = `#, fuzzy
msgid ""
msgstr "Project-Id-Version: PACKAGE VERSION\\nReport-Msgid-Bugs-To: \\nPOT-Creation-Date: 2026-12-22 21:28+0200\\nPO-Revision-Date: YEAR-MO-DA HO:MI+ZONE\\nLanguage-Team: LANGUAGE <LL@li.org>\\nMIME-Version: 1.0\\nContent-Type: text/plain; charset=UTF-8\\nContent-Transfer-Encoding: 8bit\\nX-Generator: Translate Toolkit 3.21.4\\n"

#: docs/src/index.md:1
msgid "Second"
msgstr ""

#: docs/src/index.md:5
msgid "First"
msgstr ""
`;

test("normalizeTemplatePot drops dates and line numbers and keeps order", () => {
  const normalized = normalizeTemplatePot(TEMPLATE, "index.md");
  assert.ok(!normalized.includes("POT-Creation-Date"));
  assert.ok(!normalized.includes("PO-Revision-Date"));
  assert.ok(!normalized.includes(":1"));
  assert.ok(normalized.includes('#: docs/src/index.md\nmsgid "Second"'));
  assert.ok(
    normalized.indexOf('msgid "Second"') < normalized.indexOf('msgid "First"'),
  );
});

test("orphaned PO errors name the file and translation count", () => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-guide-po-"));
  try {
    mkdirSync(join(root, "docs", "po", "it"), { recursive: true });
    writeFileSync(
      join(root, "docs", "po", "it", "translated.po"),
      `msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\\n"

msgid "One"
msgstr "Uno"

msgid "Two"
msgstr "Due"
`,
    );
    writeFileSync(
      join(root, "docs", "po", "it", "empty.po"),
      `msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\\n"

msgid "Three"
msgstr ""
`,
    );
    writeFileSync(
      join(root, "docs", "po", "it", "index.po"),
      `msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\\n"

msgid "Four"
msgstr "Quattro"
`,
    );

    const errors = orphanedPoErrors(root, ["index.md"], ["it"]);
    assert.equal(errors.length, 2);
    assert.ok(
      errors.some(
        (message) =>
          message.includes("docs/po/it/translated.po") &&
          message.includes("holds 2 translation(s)"),
      ),
    );
    assert.ok(
      errors.some(
        (message) =>
          message.includes("docs/po/it/empty.po") &&
          message.includes("holds 0 translation(s)"),
      ),
    );
    assert.ok(!errors.some((message) => message.includes("index.po")));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("callout marker validation fails when a marker is dropped or changed", () => {
  const parsed = parsePo(`msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\\n"

msgid "[!NOTE] Body"
msgstr "Body"

msgid "[!NOTE] Changed"
msgstr "[!WARNING] Cambiato"
`);
  assert.throws(
    () =>
      validateCalloutMarkers(parsed, {
        page: "installation/ota.md",
        locale: "it",
      }),
    /installation\/ota\.md.*\[!NOTE\] Body/,
  );
});

test("callout marker validation ignores fuzzy and untranslated entries", () => {
  const parsed = parsePo(`msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\\n"

msgid "[!NOTE] Empty"
msgstr ""

#, fuzzy
msgid "[!NOTE] Fuzzy"
msgstr "Body"
`);
  assert.doesNotThrow(() =>
    validateCalloutMarkers(parsed, {
      page: "installation/ota.md",
      locale: "it",
    }),
  );
});
