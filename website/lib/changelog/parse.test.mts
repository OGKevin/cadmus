import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { parseChangelog } from "./parse.ts";

const changelogPath = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../CHANGELOG.md",
);
const markdown = readFileSync(changelogPath, "utf8");

const RELEASE_HEADING =
  /^##\s+(?:\[([^\]]+)\]\(([^)]+)\)|(.+?))\s+\((\d{4}-\d{2}-\d{2})\)\s*$/;

/** Independent line scan: no parser helpers, used only to count source data. */
function countSource() {
  const releases: { title: string; bullets: string[] }[] = [];
  let current: { title: string; bullets: string[] } | null = null;
  for (const line of markdown.split(/\r?\n/)) {
    if (/^##\s+/.test(line)) {
      const match = RELEASE_HEADING.exec(line);
      current = match
        ? {
            title: (match[1] ?? match[3] ?? "").trim(),
            bullets: [],
          }
        : null;
      if (current) releases.push(current);
      continue;
    }
    if (current && /^[-*] /.test(line)) {
      current.bullets.push(line.slice(2));
    }
  }
  return releases;
}

test("matches every source release and every entry", () => {
  const source = countSource();
  const document = parseChangelog(markdown);

  assert.equal(document.releases.length, source.length);
  assert.equal(
    new Set(document.releases.map((release) => release.id)).size,
    document.releases.length,
  );
  assert.equal(
    new Set(document.releases.map((release) => release.anchor)).size,
    document.releases.length,
  );

  for (const [index, release] of document.releases.entries()) {
    const expected = source[index];
    assert.ok(expected);
    assert.equal(release.title, expected.title);
    assert.match(release.anchor, /^release-v\d+\.\d+/);
    const actualBullets = release.sections
      .flatMap((section) => section.items)
      .map((item) => item.split("\n", 1)[0]);
    assert.equal(actualBullets.length, expected.bullets.length);
    assert.deepEqual([...actualBullets].sort(), [...expected.bullets].sort());
  }

  const parsedBullets = document.releases.flatMap((release) =>
    release.sections.flatMap((section) => section.items),
  );
  const sourceBullets = source.flatMap((release) => release.bullets);
  assert.equal(parsedBullets.length, sourceBullets.length);
});

test("keeps the Cadmus Fork section and releases on both sides", () => {
  const document = parseChangelog(markdown);
  const fork = document.prose.find(
    (section) => section.title === "Cadmus Fork",
  );
  assert.ok(fork);
  assert.match(fork.content, /fork of the \[Plato\]/);

  const order = document.items.map((item) =>
    item.type === "release" ? item.release.title : item.section.title,
  );
  const forkIndex = order.indexOf("Cadmus Fork");
  assert.ok(forkIndex > 0);
  assert.ok(forkIndex < order.length - 1);
  assert.equal(order[forkIndex - 1], "0.9.46");
  assert.equal(order[forkIndex + 1], "0.9.45");
});

test("parses release headings with and without compare links", () => {
  const document = parseChangelog(`# Changelog

## [0.2.0](https://example.com/compare/v0.1.0...v0.2.0) (2020-02-01)

### Features

- linked heading

## 0.1.0 (2020-01-01)

### Bug Fixes

- plain heading
`);
  assert.deepEqual(
    document.releases.map((release) => release.id),
    ["v0.2.0", "v0.1.0"],
  );
  assert.equal(
    document.releases[0]?.url,
    "https://example.com/compare/v0.1.0...v0.2.0",
  );
  assert.equal(document.releases[1]?.url, undefined);
  assert.deepEqual(document.releases[1]?.sections[0]?.items, ["plain heading"]);
});

test("fails on an unreadable release-like heading with its line number", () => {
  assert.throws(
    () =>
      parseChangelog(`# Changelog

## [0.2.0](https://example.com/compare/v0.1.0...v0.2.0)

### Features

- no date
`),
    /Cannot parse changelog release heading on line 3/,
  );
  assert.throws(
    () =>
      parseChangelog(`# Changelog

## [0.2.0](https://example.com/compare/v0.1.0...v0.2.0) (2024-02-30)

- bad date
`),
    /Invalid changelog release date on line 3/,
  );
  assert.throws(
    () => parseChangelog("## 0.2.0\n"),
    /Cannot parse changelog release heading on line 1/,
  );
  assert.throws(
    () =>
      parseChangelog(
        "## [0.2.0](https://example.com/compare/v0.1.0...v0.2.0) (2024-02-01) trailing\n",
      ),
    /Cannot parse changelog release heading on line 1/,
  );
});

test("keeps non-release headings with links and text", () => {
  const document = parseChangelog(`## [Notes](https://example.com/notes)

A note with [a link](https://example.com).

## [0.2.0](https://example.com/compare/v0.1.0...v0.2.0) (2020-02-01)

### Features

- entry
`);
  assert.equal(document.releases.length, 1);
  assert.equal(document.prose.length, 1);
  assert.equal(document.prose[0]?.title, "[Notes](https://example.com/notes)");
  assert.match(document.prose[0]?.content ?? "", /A note with \[a link\]/);
});

test("keeps unknown groups, continuation lines and duplicates", () => {
  const document = parseChangelog(`## 1.0.0 (2021-01-01)

### Custom Group

- custom

### Features

- first line
  continued line

### Features

- second feature
`);
  const release = document.releases[0];
  assert.ok(release);
  assert.deepEqual(
    release.sections.map((section) => section.id),
    ["custom-group", "features", "features-2"],
  );
  assert.deepEqual(release.sections[1]?.items, ["first line\ncontinued line"]);
});

test("parses raw release-please star bullets without leaving markers", () => {
  const raw = `## [1.0.0](https://example.com/compare/v0.9.0...v1.0.0) (2020-01-01)

### Features

* **api:** add a backend
* **ui:** add a menu

### Bug Fixes

* keep punctuation
`;
  const document = parseChangelog(raw);
  const release = document.releases[0];
  assert.ok(release);
  assert.deepEqual(
    release.sections.map((section) => section.id),
    ["features", "bug-fixes"],
  );
  assert.deepEqual(release.sections[0]?.items, [
    "**api:** add a backend",
    "**ui:** add a menu",
  ]);
  assert.deepEqual(release.sections[1]?.items, ["keep punctuation"]);
  assert.ok(
    release.sections.every((section) =>
      section.items.every((item) => !item.startsWith("* ")),
    ),
  );
});
