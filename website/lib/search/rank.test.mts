import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { getChangelogDocument } from "../changelog/index.ts";
import { createGuideData } from "../guide/index.ts";
import { buildSearchIndex } from "./build.ts";
import { searchDocs } from "./search.ts";

const repoRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../..",
);
const messagesRoot = path.join(repoRoot, "website", "messages");
const index = buildSearchIndex(
  createGuideData({ repoRoot }),
  getChangelogDocument({ repoRoot }),
  { messagesRoot },
);

const expected: [string, string, string][] = [
  ["en", "wifi", "WiFi"],
  ["en", "event system", "Event System"],
  ["en", "installation", "Installation"],
  ["en", "settings", "Settings"],
  ["it", "installazione", "Installazioni"],
  ["it", "caratteri", "Caratteri"],
  ["en", "KoboRoot", "Installation"],
];

test("title matches outrank headings and body text on the real index", () => {
  for (const [locale, query, title] of expected) {
    const results = searchDocs(index, locale, query);
    assert.equal(
      results[0]?.page.title,
      title,
      `${locale}/${query} should open ${title}`,
    );
    assert.equal(results[0]?.hits[0]?.title, title);
  }
});

test("changelog ranks below a guide page with the same match", () => {
  const results = searchDocs(index, "en", "KoboRoot");
  const changelog = results.find((group) =>
    group.page.url.endsWith("/changelog/"),
  );
  assert.ok(changelog);
  assert.ok(results.indexOf(changelog) > 0);
});

test("shows the page once at the top of its group", () => {
  const results = searchDocs(index, "en", "settings");
  const group = results.find((item) => item.page.title === "Settings");
  assert.ok(group);
  assert.equal(group.hits[0]?.title, "Settings");
  assert.equal(group.hits[0]?.url, "/en/guide/settings/");
  assert.equal(
    new Set(group.hits.map((hit) => hit.id)).size,
    group.hits.length,
  );
});

test("snippets contain readable prose, not Markdown markers or cut words", () => {
  for (const [locale, query] of expected) {
    for (const group of searchDocs(index, locale, query)) {
      for (const hit of group.hits) {
        assert.doesNotMatch(hit.content, /\|/);
        assert.doesNotMatch(hit.content, /-----/);
        assert.doesNotMatch(hit.content, /(^|\s)>\s*>/);
        assert.doesNotMatch(
          hit.content,
          /\[!(?:NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]/i,
        );
        assert.doesNotMatch(hit.content, /^\s*[-*]\s/);
        const core = hit.content.replace(/^…/, "").replace(/…$/, "").trimEnd();
        assert.match(core, /\S/);
        assert.match(core, /\S$/);
      }
    }
  }
});
