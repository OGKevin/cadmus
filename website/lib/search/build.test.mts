import assert from "node:assert/strict";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { guideHref } from "../doc-hrefs.ts";
import { getChangelogDocument } from "../changelog/index.ts";
import { plainInlineMarkdown } from "../changelog/data.ts";
import { createGuideData } from "../guide/index.ts";
import { loadSearchLabels } from "./labels.ts";
import { buildSearchIndex } from "./build.ts";
import { cleanSearchText } from "./text.ts";
import { searchDocs } from "./search.ts";

const repoRoot = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../..",
);
const messagesRoot = path.join(repoRoot, "website", "messages");
const guide = createGuideData({ repoRoot });
const changelog = getChangelogDocument({ repoRoot });
const index = buildSearchIndex(guide, changelog, { messagesRoot });

test("covers every locale and every guide section", () => {
  const locales = guide.getLocales();
  assert.deepEqual(locales, ["en", "fr", "it"]);

  for (const locale of locales) {
    const labels = loadSearchLabels(locale, messagesRoot);
    const pages = index.pages.filter((page) => page.locale === locale);
    assert.ok(pages.length > 0, `no pages for ${locale}`);
    const sectionNames = new Set(
      guide.getPages(locale).map((page) => labels.section(page.section)),
    );
    for (const name of sectionNames) {
      assert.ok(
        pages.some((page) => page.section === name),
        `${locale} has no search pages in ${name}`,
      );
    }
    for (const section of guide.getSections(locale)) {
      const label = labels.section(section.id);
      assert.ok(
        pages.some((page) => page.section === label),
        `${locale} has no search pages in section tree ${label}`,
      );
    }
    assert.ok(
      pages.some((page) => page.section === labels.section("overview")),
      `${locale} has no overview page`,
    );
  }
});

test("has one record per locale and URL, with no duplicate hits", () => {
  const ids = index.pages.map((page) => `${page.locale}:${page.url}`);
  assert.equal(new Set(ids).size, ids.length);
  assert.equal(
    new Set(index.pages.map((page) => page.id)).size,
    index.pages.length,
  );
  for (const page of index.pages) {
    const hitIds = [
      `${page.id}:page`,
      ...page.sections.map(
        (section) => `${page.id}:${section.anchor ?? section.title}`,
      ),
    ];
    assert.equal(new Set(hitIds).size, hitIds.length, page.url);
  }
});

test("finds untranslated pages in a translated locale with their English text", () => {
  const untranslated = guide
    .getPages("fr")
    .find((page) => !page.translated && page.sourcePath !== "index.md");
  assert.ok(untranslated);
  const english = guide
    .getSearchPages("en")
    .find((page) => page.sourcePath === untranslated.sourcePath);
  const frenchRecord = index.pages.find(
    (page) => page.locale === "fr" && page.url === untranslated.url,
  );
  assert.ok(english);
  assert.ok(frenchRecord);
  const phrase = cleanSearchText(
    english.content.split(/\s+/).slice(0, 8).join(" "),
  );
  assert.ok(frenchRecord.content.includes(phrase));
  const results = searchDocs(index, "fr", phrase);
  const matching = results.find((group) => group.page.url === untranslated.url);
  assert.ok(matching, `no French search result for ${untranslated.url}`);
  assert.equal(matching.page.title, frenchRecord.title);
});

test("includes every changelog release and entry at a stable anchor", () => {
  assert.ok(changelog.releases.length > 0);
  for (const locale of guide.getLocales()) {
    const labels = loadSearchLabels(locale, messagesRoot);
    const changelogPage = index.pages.find(
      (page) =>
        page.locale === locale && page.url === `${guideHref(locale)}changelog/`,
    );
    assert.ok(changelogPage, `no changelog page for ${locale}`);
    assert.equal(changelogPage.title, labels.changelogTitle);
    assert.equal(changelogPage.section, labels.section("userGuide"));
    for (const release of changelog.releases) {
      const section = changelogPage.sections.find(
        (item) => item.anchor === release.anchor,
      );
      assert.ok(section, `${locale} missing ${release.anchor}`);
      for (const group of release.sections) {
        for (const item of group.items) {
          const firstLine = plainInlineMarkdown(item.split("\n", 1)[0] ?? "");
          assert.ok(
            section.content.includes(firstLine.slice(0, 40)),
            `${locale} missing entry: ${firstLine}`,
          );
        }
      }
    }
    const fork = changelogPage.sections.find(
      (section) => section.title === "Cadmus Fork",
    );
    assert.ok(fork);
  }

  const latest = changelog.releases[0];
  assert.ok(latest);
  const breaking = latest.sections.find(
    (section) => section.kind === "breaking",
  );
  assert.ok(breaking);
  const phrase = breaking.items[0]?.slice(0, 60) ?? "";
  const results = searchDocs(index, "en", phrase);
  const hit = results
    .flatMap((group) => group.hits)
    .find((item) => item.url.endsWith(`#${latest.anchor}`));
  assert.ok(hit, "changelog search result does not link to the release");
});

test("never exposes raw callout markers", () => {
  assert.doesNotMatch(
    JSON.stringify(index),
    /\[!(?:NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]/i,
  );
});

test("only returns the requested locale", () => {
  const results = searchDocs(index, "it", "Linux");
  for (const group of results) {
    assert.equal(group.page.locale, "it");
  }
});

test("uses translated section names and English fallbacks", () => {
  const french = loadSearchLabels("fr", messagesRoot);
  const italian = loadSearchLabels("it", messagesRoot);
  assert.equal(french.section("userGuide"), "Guide de l'utilisateur");
  assert.equal(french.section("overview"), "Overview");
  assert.equal(french.changelogTitle, "Changelog");
  assert.equal(italian.section("contributorGuide"), "Guida Dei Collaboratori");
  assert.equal(italian.changelogTitle, "Changelog");

  const frenchChangelog = index.pages.find(
    (page) => page.url === `${guideHref("fr")}changelog/`,
  );
  assert.equal(frenchChangelog?.title, "Changelog");
  assert.equal(frenchChangelog?.section, "Guide de l'utilisateur");
});
