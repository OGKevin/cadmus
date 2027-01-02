import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import test from "node:test";
import { remark } from "remark";
import remarkGfm from "remark-gfm";
import remarkRehype from "remark-rehype";
import rehypeStringify from "rehype-stringify";
import {
  createBlocksParser,
  rehypeRawAsText,
  rehypeRewriteDocLinks,
  remarkCallouts,
  remarkHtmlElements,
} from "./guide/remark.ts";
import { createGuideData, guideData } from "./guide/index.ts";
import {
  collectMermaidNodes,
  fenceBlocks,
  prepareMarkdown,
  rewriteDocHref,
  sanitizeAssetUrl,
  sanitizeLinkUrl,
  stripHtmlComments,
} from "./guide/markdown.ts";

type Fixture = {
  root: string;
  data: ReturnType<typeof createGuideData>;
};

function write(path: string, content: string): void {
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, content);
}

function fixture(t: test.TestContext): Fixture {
  const root = mkdtempSync(join(tmpdir(), "cadmus-guide-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  write(
    join(root, "docs/src/navigation.json"),
    JSON.stringify({
      overview: { page: "index.md", label: "Overview" },
      sections: [
        {
          id: "userGuide",
          pages: [{ page: "other.md", label: "Other" }],
        },
      ],
    }),
  );
  write(
    join(root, "docs/src/index.md"),
    "# English title\n\nBody in English.\n",
  );
  write(
    join(root, "docs/src/other.md"),
    "# Other\n\n## Existing heading\n\nMore text.\n",
  );
  write(
    join(root, "website/messages/en.json"),
    JSON.stringify({
      guide: { pageLabels: { Overview: "Overview", Other: "Other" } },
    }),
  );
  write(join(root, "website/messages/fr.json"), "{}");
  return { root, data: createGuideData({ repoRoot: root }) };
}

function withNavigation(t: test.TestContext, navigation: unknown): string {
  const { root } = fixture(t);
  write(join(root, "docs/src/navigation.json"), JSON.stringify(navigation));
  return root;
}

function addTranslation(
  root: string,
  sourcePath: string,
  content: string,
): void {
  write(join(root, "docs/i18n/fr", sourcePath), content);
}

function addTranslations(
  root: string,
  entries: ReadonlyArray<readonly [string, string]>,
): void {
  for (const [sourcePath, content] of entries) {
    write(join(root, "docs/i18n/fr", sourcePath), content);
  }
}
function renderHtml(
  body: string,
  sourcePath: string,
  options: ReturnType<typeof guideData.getLinkOptions>,
): string {
  const parseBlocks = createBlocksParser();
  return String(
    remark()
      .use(remarkGfm)
      .use(remarkHtmlElements, parseBlocks)
      .use(remarkRehype, { allowDangerousHtml: true })
      .use(rehypeRawAsText)
      .use(rehypeRewriteDocLinks, options)
      .use(rehypeStringify)
      .processSync(body),
  );
}

test("include starting at line two keeps later lines and drops the first", (t) => {
  const { root, data } = fixture(t);
  write(join(root, "docs/src/line-fixture.txt"), "alpha\nbeta\ngamma\n");
  write(
    join(root, "docs/src/index.md"),
    "# Start\n\n{{#include line-fixture.txt:2:}}\n",
  );

  const markdown = data.getMarkdown("en", "index.md");
  assert.match(markdown, /beta\ngamma/);
  assert.doesNotMatch(markdown, /alpha/);
});

test("a backslash shows an include directive literally", (t) => {
  const { root, data } = fixture(t);
  write(
    join(root, "docs/src/index.md"),
    "# Start\n\n`\\{{#include missing.txt}}`\n",
  );

  const markdown = data.getMarkdown("en", "index.md");
  assert.match(markdown, /\{\{#include missing\.txt\}\}/);
});

test("include starting at line three drops the first two lines", (t) => {
  const { root, data } = fixture(t);
  write(join(root, "docs/src/line-fixture.txt"), "alpha\nbeta\ngamma\ndelta\n");
  write(
    join(root, "docs/src/index.md"),
    "# Start\n\n{{#include line-fixture.txt:3:}}\n",
  );

  const markdown = data.getMarkdown("en", "index.md");
  assert.match(markdown, /gamma\ndelta/);
  assert.doesNotMatch(markdown, /alpha/);
  assert.doesNotMatch(markdown, /beta/);
});

test("raw HTML is kept and API anchors gain the locale prefix", (t) => {
  const { root, data } = fixture(t);
  write(
    join(root, "docs/src/index.md"),
    [
      "# Start",
      "",
      '<div align="center">Centered</div>',
      "",
      "<details><summary>More</summary>Inside</details>",
      "",
      '<a href="/api/cadmus_core/enum.Event.html#variant.Exit">Exit</a>',
    ].join("\n"),
  );

  const markdown = data.getMarkdown("fr", "index.md");
  assert.match(markdown, /<div align="center">/);
  assert.match(markdown, /<details>/);
  assert.match(markdown, /<summary>/);
  assert.match(
    markdown,
    /href="\/fr\/api\/cadmus_core\/enum\.Event\.html#variant\.Exit"/,
  );
});

test("a screenshots block becomes captioned steps in order", (t) => {
  const { data } = fixture(t);
  const html = renderHtml(
    '<div class="screenshots">\n\n![Pick one](./a.png)\n\n![Confirm it](./b.png)\n\n</div>\n',
    "index.md",
    data.getLinkOptions("en", "index.md"),
  );

  assert.match(html, /<ol class="doc-screenshots">/);
  assert.match(
    html,
    /<li><img[^>]*a\.png[^>]*><span aria-hidden="true">Pick one<\/span><\/li>\s*<li><img[^>]*b\.png[^>]*><span aria-hidden="true">Confirm it<\/span><\/li>/,
  );
});

test("a centered block wraps its content in a centered div", (t) => {
  const { data } = fixture(t);
  const html = renderHtml(
    '<div align="center">\n\nCentered words\n\n</div>\n',
    "index.md",
    data.getLinkOptions("en", "index.md"),
  );

  assert.match(
    html,
    /<div align="center" style="text-align: center">\s*<p>Centered words<\/p>\s*<\/div>/,
  );
  assert.doesNotMatch(html, /(&#x3C;|&lt;)\/?div/);
});

test("generated translation loads the page and keeps its navigation label", (t) => {
  const { root, data } = fixture(t);
  const content = "# Titre français\n\nCorps traduit.\n";
  addTranslation(root, "index.md", content);

  const page = data.getPage("fr", []);
  assert.equal(page?.translated, true);
  assert.equal(page?.title, "Titre français");
  assert.equal(page?.label, "Overview");
});

test("different include lines show English and warn with the page name", (t) => {
  const { root, data } = fixture(t);
  write(join(root, "docs/src/line-fixture.txt"), "alpha\nbeta\ngamma\n");
  write(
    join(root, "docs/src/index.md"),
    "# English title\n\n{{#include line-fixture.txt:2:}}\n",
  );
  const translated = "# Titre français\n\n{{#include line-fixture.txt:3:}}\n";
  addTranslation(root, "index.md", translated);

  const warnings: string[] = [];
  const original = console.warn;
  console.warn = (message: string) => warnings.push(message);
  let page;
  try {
    page = data.getPage("fr", []);
  } finally {
    console.warn = original;
  }

  assert.equal(page?.translated, false);
  assert.equal(page?.title, "English title");
  assert.ok(warnings.some((message) => message.includes("index.md")));
});

test("missing include fails the build naming the page", (t) => {
  const { root, data } = fixture(t);
  write(
    join(root, "docs/src/index.md"),
    "# Start\n\n{{#include nonexistent.txt:2:}}\n",
  );

  assert.throws(
    () => data.getMarkdown("en", "index.md"),
    (error: unknown) =>
      error instanceof Error && error.message.includes("index.md"),
  );
});

test("broken heading link fails the build naming the page", (t) => {
  const { root, data } = fixture(t);
  write(
    join(root, "docs/src/index.md"),
    "# Start\n\n[broken](other.md#missing-heading)\n",
  );

  assert.throws(
    () => data.getPages("en"),
    (error: unknown) =>
      error instanceof Error &&
      error.message.includes("index.md") &&
      error.message.includes("Broken heading link"),
  );
});

test("translated headings keep English ids for links from another page", (t) => {
  const { root, data } = fixture(t);
  write(
    join(root, "docs/src/index.md"),
    "# English title\n\n[Section](other.md#existing-heading)\n",
  );
  write(
    join(root, "docs/src/other.md"),
    "# Other\n\n## Existing heading\n\nMore text.\n",
  );
  addTranslations(root, [
    ["index.md", "# Titre\n\n[Section](other.md#existing-heading)\n"],
    ["other.md", "# Autre\n\n## Intitulé existant\n\nTexte.\n"],
  ]);

  const pages = data.getPages("fr");
  const other = pages.find((page) => page.sourcePath === "other.md");
  assert.equal(other?.translated, true);
  assert.ok(other?.toc.some((item) => item.url === "#existing-heading"));
});

test("a heading count mismatch falls back to English with a warning", (t) => {
  const { root, data } = fixture(t);
  write(
    join(root, "docs/src/other.md"),
    "# Other\n\n## First heading\n\nText.\n\n## Second heading\n\nMore.\n",
  );
  addTranslations(root, [["other.md", "# Autre\n\n## Seul titre\n\nTexte.\n"]]);

  const warnings: string[] = [];
  const original = console.warn;
  console.warn = (message: string) => warnings.push(message);
  let page;
  try {
    page = data.getPage("fr", ["other"]);
  } finally {
    console.warn = original;
  }

  assert.equal(page?.translated, false);
  assert.equal(page?.title, "Other");
  assert.ok(warnings.some((message) => message.includes("other.md")));
});

test("explicit heading ids keep working in translations", (t) => {
  const { root, data } = fixture(t);
  write(
    join(root, "docs/src/index.md"),
    "# English title\n\n[Section](other.md#custom-id)\n",
  );
  write(
    join(root, "docs/src/other.md"),
    "# Other\n\n## Existing heading [#custom-id]\n\nMore text.\n",
  );
  addTranslations(root, [
    ["index.md", "# Titre\n\n[Section](other.md#custom-id)\n"],
    ["other.md", "# Autre\n\n## Intitulé existant {#custom-id}\n\nTexte.\n"],
  ]);

  const pages = data.getPages("fr");
  const other = pages.find((page) => page.sourcePath === "other.md");
  assert.equal(other?.translated, true);
  assert.ok(other?.toc.some((item) => item.url === "#custom-id"));
});
test("English heading ids win over explicit translation ids", (t) => {
  const { root, data } = fixture(t);
  write(
    join(root, "docs/src/other.md"),
    "# Other\n\n## Existing heading [#english-id]\n\nMore text.\n",
  );
  addTranslation(
    root,
    "other.md",
    "# Autre\n\n## Intitulé existant {#wrong-id}\n\nTexte.\n",
  );

  const page = data.getPage("fr", ["other"]);
  assert.equal(page?.translated, true);
  assert.ok(page?.toc.some((item) => item.url === "#english-id"));
  assert.ok(!page?.toc.some((item) => item.url === "#wrong-id"));
});

test("important callouts get the important type", () => {
  const processor = remark().use(remarkGfm).use(remarkCallouts);
  const tree = processor.runSync(
    processor.parse("> [!IMPORTANT]\n> Take care.\n"),
  ) as { children?: Array<{ data?: { hProperties?: { type?: string } } }> };
  assert.equal(tree.children?.[0]?.data?.hProperties?.type, "important");
});

test("broken links in translations fall back to English with a locale warning", (t) => {
  const { root, data } = fixture(t);
  addTranslation(root, "index.md", "# Titre\n\n[bad](missing.md)\n");

  const warnings: string[] = [];
  const original = console.warn;
  console.warn = (message: string) => warnings.push(String(message));
  let page;
  try {
    page = data.getPage("fr", []);
  } finally {
    console.warn = original;
  }

  assert.equal(page?.translated, false);
  assert.equal(page?.title, "English title");
  assert.ok(
    warnings.some(
      (message) => message.includes("fr") && message.includes("index.md"),
    ),
  );
});

test("a docs page missing from navigation is rejected with its locale", (t) => {
  const { root, data } = fixture(t);
  write(join(root, "docs/src/orphan.md"), "# Orphan\n");
  write(
    join(root, "docs/src/index.md"),
    "# English title\n\n[orphan](orphan.md)\n",
  );

  assert.throws(
    () => data.getPages("en"),
    (error: unknown) =>
      error instanceof Error &&
      error.message.includes("en") &&
      error.message.includes("not in docs/src/navigation.json"),
  );
});

test("repository links rewrite to GitHub blob URLs from the English file", (t) => {
  const { root, data } = fixture(t);
  write(join(root, "README.md"), "# Repo\n");
  write(
    join(root, "docs/src/index.md"),
    "# English title\n\n[repo](../../README.md)\n",
  );

  const page = data.getPage("en", []);
  assert.ok(page);
  const html = renderHtml(
    page.body,
    page.sourcePath,
    data.getLinkOptions("en", page.sourcePath),
  );
  assert.match(
    html,
    /href="https:\/\/github\.com\/OGKevin\/cadmus\/blob\/master\/README\.md"/,
  );
});

test("links from included files resolve relative to the included file", (t) => {
  const { root, data } = fixture(t);
  write(join(root, "README.md"), "# Repo\n");
  write(join(root, "shared/note.md"), "[repo](../README.md)\n");
  write(
    join(root, "docs/src/index.md"),
    "# English title\n\n{{#include ../../shared/note.md}}\n",
  );

  const page = data.getPage("en", []);
  assert.ok(page);
  const html = renderHtml(
    page.body,
    page.sourcePath,
    data.getLinkOptions("en", page.sourcePath),
  );
  assert.match(
    html,
    /href="https:\/\/github\.com\/OGKevin\/cadmus\/blob\/master\/README\.md"/,
  );
});

test("every rendered API anchor is a link on every page and locale", () => {
  for (const locale of guideData.getLocales()) {
    for (const page of guideData.getPages(locale)) {
      const prose = page.body
        .replace(/```[\s\S]*?```/g, "")
        .replace(/`[^`\n]*`/g, "");
      const expected = (prose.match(/href="\/api\//g) ?? []).length;
      const html = renderHtml(
        page.body,
        page.sourcePath,
        guideData.getLinkOptions(locale, page.sourcePath),
      );
      const rendered = (
        html.match(new RegExp(`href="/${locale}/api/`, "g")) ?? []
      ).length;
      assert.equal(rendered, expected, `${locale} ${page.sourcePath}`);
      assert.ok(!html.includes("&lt;a href="), `${locale} ${page.sourcePath}`);
    }
  }
});

test("English labels use navigation names while titles keep the H1", (t) => {
  const { root, data } = fixture(t);
  write(join(root, "docs/src/other.md"), "# Different H1\n\nBody.\n");

  const overview = data.getPage("en", []);
  const other = data.getPage("en", ["other"]);
  assert.equal(overview?.title, "English title");
  assert.equal(overview?.label, "Overview");
  assert.equal(other?.title, "Different H1");
  assert.equal(other?.label, "Other");
  assert.equal(other?.previous?.title, "Overview");
});

test("navigation labels use message keys and untranslated pages keep English", (t) => {
  const { root, data } = fixture(t);
  write(join(root, "docs/src/other.md"), "# Other heading\n\nBody.\n");
  write(
    join(root, "website/messages/fr.json"),
    JSON.stringify({ guide: { pageLabels: { Overview: "Vue d'ensemble" } } }),
  );
  addTranslation(root, "index.md", "# Titre français\n\nCorps.\n");

  const translated = data.getPage("fr", []);
  const untranslated = data.getPage("fr", ["other"]);
  assert.equal(translated?.translated, true);
  assert.equal(translated?.title, "Titre français");
  assert.equal(translated?.label, "Vue d'ensemble");
  assert.equal(untranslated?.translated, false);
  assert.equal(untranslated?.title, "Other heading");
  assert.equal(untranslated?.label, "Other");
  assert.equal(untranslated?.previous?.title, "Vue d'ensemble");

  const section = data.getSections("fr")[0];
  assert.deepEqual(
    section.items.map((item) => item.label),
    ["Other", "Changelog"],
  );
});

test("navigation rejects a label key missing from en.json", (t) => {
  const root = withNavigation(t, {
    overview: { page: "index.md", label: "missingLabel" },
    sections: [],
  });

  assert.throws(
    () => createGuideData({ repoRoot: root }),
    (error: unknown) =>
      error instanceof Error &&
      error.message.includes("guide.pageLabels.missingLabel") &&
      error.message.includes("website/messages/en.json"),
  );
});

test("navigation rejects an unknown section id", (t) => {
  const root = withNavigation(t, {
    overview: { page: "index.md" },
    sections: [{ id: "mystery", pages: ["other.md"] }],
  });

  assert.throws(
    () => createGuideData({ repoRoot: root }),
    (error: unknown) =>
      error instanceof Error &&
      error.message.includes("navigation.json") &&
      error.message.includes("mystery"),
  );
});

test("navigation rejects a repeated section id", (t) => {
  const root = withNavigation(t, {
    overview: { page: "index.md" },
    sections: [
      { id: "userGuide", pages: ["other.md"] },
      { id: "userGuide", pages: [] },
    ],
  });

  assert.throws(
    () => createGuideData({ repoRoot: root }),
    (error: unknown) =>
      error instanceof Error &&
      error.message.includes("navigation.json") &&
      error.message.includes("userGuide"),
  );
});

test("navigation rejects a page listed twice", (t) => {
  const root = withNavigation(t, {
    overview: { page: "index.md" },
    sections: [{ id: "userGuide", pages: ["other.md", { page: "other.md" }] }],
  });

  assert.throws(
    () => createGuideData({ repoRoot: root }),
    (error: unknown) =>
      error instanceof Error &&
      error.message.includes("navigation.json") &&
      error.message.includes("other.md"),
  );
});

test("navigation rejects a page file that does not exist", (t) => {
  const root = withNavigation(t, {
    overview: { page: "index.md" },
    sections: [{ id: "userGuide", pages: ["missing.md"] }],
  });

  assert.throws(
    () => createGuideData({ repoRoot: root }),
    (error: unknown) =>
      error instanceof Error &&
      error.message.includes("navigation.json") &&
      error.message.includes("missing.md"),
  );
});

test("navigation rejects an unknown property on a page entry", (t) => {
  const root = withNavigation(t, {
    overview: { page: "index.md" },
    sections: [
      { id: "userGuide", pages: [{ page: "other.md", nested: true }] },
    ],
  });

  assert.throws(
    () => createGuideData({ repoRoot: root }),
    (error: unknown) =>
      error instanceof Error &&
      error.message.includes("navigation.json") &&
      error.message.includes("nested"),
  );
});

test("Mermaid collection ignores an example nested in another fence", () => {
  const processor = remark().use(remarkGfm);
  const tree = processor.parse(
    [
      "```mermaid",
      "graph TD",
      "  a --> b",
      "```",
      "",
      "````markdown",
      "```mermaid",
      "flowchart LR",
      "```",
      "````",
    ].join("\n"),
  );

  assert.deepEqual(
    collectMermaidNodes(tree).map((node) => node.value),
    ["graph TD\n  a --> b"],
  );
});

test("stripHtmlComments removes several comments", () => {
  assert.equal(stripHtmlComments("a<!-- one -->b<!-- two -->c"), "abc");
});

test("stripHtmlComments removes multi-line comments", () => {
  assert.equal(
    stripHtmlComments("before\n<!--\nmulti\nline\n-->\nafter"),
    "before\n\nafter",
  );
});

test("stripHtmlComments drops an unterminated comment", () => {
  assert.equal(stripHtmlComments("keep<!-- never closed"), "keep");
  assert.equal(stripHtmlComments("keep<!--"), "keep");
});

test("stripHtmlComments does not create a comment by joining text", () => {
  const result = stripHtmlComments("<!-<!-- x -->- y -->");
  assert.equal(result.includes("<!--"), false);
  assert.equal(result, "");
});

test("comments inside fenced and inline code are kept", () => {
  const markdown = [
    "# Title",
    "",
    "Outside <!-- hidden --> text.",
    "",
    "Inline `<!-- keep inline -->` code.",
    "",
    "```html",
    "<!-- keep fenced -->",
    "```",
  ].join("\n");
  const prepared = prepareMarkdown(markdown, "/tmp/index.md", "index.md");
  assert.equal(prepared.includes("hidden"), false);
  assert.ok(prepared.includes("`<!-- keep inline -->`"));
  assert.ok(prepared.includes("<!-- keep fenced -->"));
});

test("fenceBlocks handles many blockquote markers linearly", () => {
  const input = ">" + "\t>".repeat(50_000);
  const started = performance.now();
  const fences = fenceBlocks(input);
  const elapsed = performance.now() - started;
  assert.deepEqual(fences, []);
  assert.ok(elapsed < 1000, `fenceBlocks took ${elapsed}ms`);
});

test("link and asset URLs use a scheme allowlist", () => {
  const options = {
    docsRoot: "/tmp",
    sourcePath: "index.md",
    locale: "en",
    basePath: "",
    assetPrefix: "",
  };
  for (const url of [
    "javascript:alert(1)",
    "JaVaScRiPt:alert(1)",
    "java\tscript:alert(1)",
    " javascript:alert(1)",
    "\u0001javascript:alert(1)",
    "vbscript:msgbox(1)",
    "data:text/html,<script>alert(1)</script>",
    "file:///etc/passwd",
    "blob:https://example.com/id",
  ]) {
    assert.equal(sanitizeLinkUrl(url), "", url);
    assert.equal(rewriteDocHref(url, options), "", url);
  }
  for (const url of [
    "https://example.com",
    "http://example.com",
    "mailto:a@b.c",
    "#x",
    "../a.md",
    "/api/cadmus_core/index.html",
  ]) {
    assert.equal(sanitizeLinkUrl(url), url, url);
  }
  assert.equal(
    rewriteDocHref("https://example.com", options),
    "https://example.com",
  );
  assert.equal(rewriteDocHref("mailto:a@b.c", options), "mailto:a@b.c");
  assert.equal(rewriteDocHref("#x", options), "#x");
  assert.equal(rewriteDocHref("../a.md", options), "../a.md");
  assert.equal(
    rewriteDocHref("/api/cadmus_core/index.html", options),
    "/en/api/cadmus_core/index.html",
  );

  assert.equal(
    sanitizeAssetUrl("data:text/html,<script>alert(1)</script>"),
    "",
  );
  assert.equal(
    sanitizeAssetUrl("data:image/png;base64,AAAA"),
    "data:image/png;base64,AAAA",
  );
  assert.equal(
    sanitizeAssetUrl("https://example.com/a.png"),
    "https://example.com/a.png",
  );
  assert.equal(sanitizeAssetUrl("javascript:alert(1)"), "");
  assert.equal(sanitizeAssetUrl("mailto:a@b.c"), "");
});

test("translated raw HTML stays text and dangerous links are removed", (t) => {
  const { root, data } = fixture(t);
  addTranslation(
    root,
    "index.md",
    [
      "# Titre français",
      "",
      '<script>alert("raw")</script>',
      "",
      "[bad](javascript:alert(1))",
    ].join("\n"),
  );

  const page = data.getPage("fr", []);
  assert.ok(page);
  assert.equal(page.translated, true);
  const html = renderHtml(
    page.body,
    page.sourcePath,
    data.getLinkOptions("fr", page.sourcePath),
  );
  assert.doesNotMatch(html, /javascript:/i);
  assert.doesNotMatch(html, /<script/i);
  assert.match(html, /&#x3C;script>/);
});
