import assert from "node:assert/strict";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import JSZip from "jszip";
import { remark } from "remark";
import remarkGfm from "remark-gfm";
import { extractFirstH1, fallbackTitleForPath } from "../guide/markdown.ts";
import { loadNavigation } from "../guide/navigation.ts";
import type { NavigationPage } from "../guide/navigation.ts";
import { buildEpub } from "../../scripts/build-epub.mjs";

const require = createRequire(import.meta.url);
const sax = require("sax");

const websiteRoot = resolve(
  dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);
const repoRoot = resolve(websiteRoot, "..");
const epubPath = join(
  repoRoot,
  "docs",
  "book",
  "epub",
  "Cadmus Documentation.epub",
);

type ExpectedPage = {
  path: string;
  title: string;
  label: string;
  section: string;
  children: ExpectedPage[];
};

function readNavigation() {
  const docsRoot = join(repoRoot, "docs", "src");
  const navigation = loadNavigation(join(docsRoot, "navigation.json"));
  const messages = JSON.parse(
    readFileSync(join(repoRoot, "website", "messages", "en.json"), "utf8"),
  ) as {
    guide?: {
      sections?: Record<string, string>;
      pageLabels?: Record<string, string>;
    };
    changelog?: { title?: string };
  };
  const pages: ExpectedPage[] = [];

  function build(node: NavigationPage, section: string): ExpectedPage {
    const absolutePath = join(docsRoot, node.page);
    const { title } = extractFirstH1(
      readFileSync(absolutePath, "utf8"),
      fallbackTitleForPath(node.page),
    );
    let label = title;
    if (node.label !== undefined) {
      const resolved = messages.guide?.pageLabels?.[node.label];
      if (!resolved) {
        throw new Error(
          `Missing English page label guide.pageLabels.${node.label}`,
        );
      }
      label = resolved;
    }
    const page: ExpectedPage = {
      path: node.page,
      title,
      label,
      section,
      children: [],
    };
    pages.push(page);
    page.children = node.children.map((child) => build(child, section));
    return page;
  }

  const root = [build(navigation.overview, "overview")];
  const sections: { name: string; items: ExpectedPage[] }[] = [];
  for (const section of navigation.sections) {
    const name = messages.guide?.sections?.[section.id];
    if (!name) {
      throw new Error(`Missing English section title for ${section.id}`);
    }
    const items = section.pages.map((node) => build(node, section.id));
    sections.push({ name, items });

    if (
      section.id === "userGuide" &&
      !pages.some((p) => p.path === "CHANGELOG.md")
    ) {
      const { title } = extractFirstH1(
        readFileSync(join(repoRoot, "CHANGELOG.md"), "utf8"),
        "Changelog",
      );
      const page: ExpectedPage = {
        path: "CHANGELOG.md",
        title,
        label: messages.changelog?.title || "Changelog",
        section: "userGuide",
        children: [],
      };
      pages.push(page);
      items.push(page);
    }
  }
  return { pages, root, sections };
}

function escapeXml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&apos;");
}

function parseXml(text: string, name: string): void {
  const parser = sax.parser(true, { xmlns: false, lowercase: false });
  const errors: string[] = [];
  parser.onerror = (error: Error) => {
    errors.push(error.message);
  };
  parser.write(text).close();
  assert.deepEqual(errors, [], `${name} must be well-formed XML`);
}

type TocNode = {
  title: string;
  href?: string;
  children: TocNode[];
};

function parseToc(text: string): TocNode[] {
  const parser = sax.parser(true, { xmlns: false, lowercase: false });
  const roots: TocNode[] = [];
  const stack: TocNode[] = [];
  const lists: TocNode[][] = [];
  let current: TocNode | undefined;
  let textTarget: TocNode | undefined;
  let textBuffer = "";

  function flushText() {
    if (textTarget && textBuffer.trim().length > 0) {
      if (!textTarget.title) {
        textTarget.title = textBuffer.trim();
      }
    }
    textBuffer = "";
  }

  parser.onopentag = (node: {
    name: string;
    attributes: Record<string, string>;
  }) => {
    flushText();
    if (node.name === "ol") {
      lists.push([]);
    } else if (node.name === "li") {
      current = {
        title: "",
        children: [],
      };
      stack.push(current);
    } else if (node.name === "a" && current) {
      current.href = node.attributes.href;
      textTarget = current;
    } else if (node.name === "span" && current) {
      textTarget = current;
    }
  };
  parser.ontext = (value: string) => {
    textBuffer += value;
  };
  parser.onclosetag = (name: string) => {
    flushText();
    if (name === "a" || name === "span") {
      textTarget = undefined;
    } else if (name === "li") {
      const item = stack.pop();
      if (!item) {
        return;
      }
      const parentList = lists.at(-1);
      parentList?.push(item);
      current = stack.at(-1);
    } else if (name === "ol") {
      const items = lists.pop();
      if (!items) {
        return;
      }
      const parent = stack.at(-1);
      if (parent) {
        parent.children.push(...items);
      } else {
        roots.push(...items);
      }
    }
  };
  parser.write(text).close();
  return roots;
}

function collectToc(toc: TocNode[]): TocNode[] {
  return toc.flatMap((entry) => [entry, ...collectToc(entry.children)]);
}

function sourceMermaidCount(): number {
  let count = 0;
  const processor = remark().use(remarkGfm);
  type MdNode = { type: string; lang?: string | null; children?: MdNode[] };
  function visit(node: MdNode) {
    if (node.type === "code" && node.lang === "mermaid") {
      count += 1;
    }
    for (const child of node.children ?? []) {
      visit(child);
    }
  }
  const docsRoot = join(repoRoot, "docs", "src");
  function walk(dir: string) {
    for (const name of readdirSync(dir)) {
      const path = join(dir, name);
      if (statSync(path).isDirectory()) {
        walk(path);
      } else if (name.endsWith(".md")) {
        visit(processor.parse(readFileSync(path, "utf8")) as unknown as MdNode);
      }
    }
  }
  walk(docsRoot);
  return count;
}

function stripCode(html: string): string {
  return html
    .replace(/<pre\b[\s\S]*?<\/pre>/gi, "")
    .replace(/<code\b[\s\S]*?<\/code>/gi, "");
}

test("the built EPUB carries every page in navigation order", async () => {
  if (!existsSync(epubPath)) {
    await buildEpub({ repoRoot });
  }
  const zip = await JSZip.loadAsync(readFileSync(epubPath));
  const expected = readNavigation();
  const chapterNames = Array.from(
    { length: expected.pages.length },
    (_, i) => `OEBPS/chapter-${i + 1}.xhtml`,
  );

  for (const [index, page] of expected.pages.entries()) {
    const chapter = zip.file(chapterNames[index]);
    assert.ok(
      chapter,
      `missing chapter ${chapterNames[index]} for ${page.path}`,
    );
    const html = await chapter.async("string");
    const heading = `<h1>${escapeXml(page.title)}</h1>`;
    assert.equal(
      html.split(heading).length - 1,
      1,
      `chapter for ${page.path} must have its title exactly once`,
    );
  }

  const changelogIndex = expected.pages.findIndex(
    (page) => page.path === "CHANGELOG.md",
  );
  const contributorIndex = expected.pages.findIndex(
    (page) => page.section === "contributorGuide",
  );
  assert.ok(changelogIndex >= 0 && changelogIndex < contributorIndex);
  const changelog = await zip
    .file(chapterNames[changelogIndex])
    .async("string");
  const headings = readFileSync(join(repoRoot, "CHANGELOG.md"), "utf8")
    .split(/\r?\n/)
    .filter((line) => /^## /.test(line))
    .map((line) => line.replace(/^##\s+/, "").trim());
  assert.ok(headings.length > 0);
  for (const heading of headings) {
    const label = /^\[([^\]]+)\]/.exec(heading)?.[1] ?? heading;
    assert.ok(
      changelog.includes(escapeXml(label)),
      `missing changelog heading ${heading}`,
    );
  }
  assert.match(changelog, /BREAKING CHANGES/);
});

test("the EPUB has a nested contents list matching navigation", async () => {
  const zip = await JSZip.loadAsync(readFileSync(epubPath));
  const tocText = await zip.file("OEBPS/toc.xhtml").async("string");
  parseXml(tocText, "OEBPS/toc.xhtml");
  const toc = parseToc(tocText);
  const expected = readNavigation();
  const labels = collectToc(toc).map((entry) => entry.title);
  for (const section of expected.sections) {
    assert.ok(
      labels.includes(section.name),
      `contents must include the ${section.name} section`,
    );
  }
  function labelsFor(items: ExpectedPage[]): string[] {
    return items.flatMap((item) => [item.label, ...labelsFor(item.children)]);
  }
  const expectedLabels = [
    ...expected.root.map((page) => page.label),
    ...expected.sections.flatMap((section) => [
      section.name,
      ...labelsFor(section.items),
    ]),
  ];
  assert.deepEqual(
    collectToc(toc).map((entry) => entry.title),
    expectedLabels,
  );
  const chapterHrefs = collectToc(toc)
    .map((entry) => entry.href)
    .filter((href): href is string => Boolean(href));
  assert.ok(chapterHrefs.length >= expected.pages.length);
  assert.ok(
    toc.some((entry) =>
      entry.children.some((child) => child.children.length > 0),
    ),
    "contents must nest pages under their parent pages",
  );
  for (const href of chapterHrefs) {
    const { path } = splitHref(href);
    assert.ok(
      zip.file(`OEBPS/${path}`),
      `toc points at missing chapter ${href}`,
    );
  }
});

function splitHref(href: string) {
  const hashIndex = href.indexOf("#");
  return {
    path: hashIndex === -1 ? href : href.slice(0, hashIndex),
    hash: hashIndex === -1 ? "" : href.slice(hashIndex + 1),
  };
}

test("diagrams are PNGs and no Markdown-only syntax survives", async () => {
  const zip = await JSZip.loadAsync(readFileSync(epubPath));
  const chapters = Object.keys(zip.files).filter((name) =>
    /^OEBPS\/chapter-\d+\.xhtml$/.test(name),
  );
  let diagrams = 0;
  for (const name of chapters) {
    const html = await zip.file(name).async("string");
    const prose = stripCode(html);
    assert.doesNotMatch(prose, /\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]/);
    assert.doesNotMatch(prose, /\{\{\s*#include/);
    assert.doesNotMatch(prose, /```mermaid|language-mermaid/);
    for (const match of html.matchAll(/class="mermaid-diagram"/g)) {
      diagrams += 1;
      assert.ok(match);
    }
    for (const match of html.matchAll(/<img[^>]+src="([^"]+)"/g)) {
      const src = match[1];
      const { path } = splitHref(src);
      const image = zip.file(`OEBPS/${path}`);
      assert.ok(image, `missing image ${src} in ${name}`);
      const bytes = await image.async("nodebuffer");
      assert.equal(
        bytes.subarray(1, 4).toString("ascii"),
        "PNG",
        `${src} must be a PNG`,
      );
    }
  }
  assert.equal(diagrams, sourceMermaidCount());
});

test("details are visible, links resolve and chapters are valid XHTML", async () => {
  const zip = await JSZip.loadAsync(readFileSync(epubPath));
  const xhtml = Object.keys(zip.files).filter((name) =>
    name.endsWith(".xhtml"),
  );
  for (const name of xhtml) {
    const html = await zip.file(name).async("string");
    parseXml(html, name);
    for (const match of stripCode(html).matchAll(/\b(?:href|src)="([^"]*)"/g)) {
      const raw = match[1];
      assert.doesNotMatch(raw, /^file:/, `${name} keeps a local file URL`);
      if (
        !raw ||
        raw.startsWith("#") ||
        /^[a-z][a-z0-9+.-]*:/i.test(raw) ||
        raw.startsWith("//")
      ) {
        continue;
      }
      const { path, hash } = splitHref(raw);
      const target = `OEBPS/${path}`;
      assert.ok(zip.file(target), `${name} has a broken link to ${raw}`);
      if (hash) {
        const targetHtml = await zip.file(target).async("string");
        assert.ok(
          targetHtml.includes(`id="${hash}"`) ||
            targetHtml.includes(`name="${hash}"`),
          `${name} has a broken anchor ${raw}`,
        );
      }
    }
    assert.doesNotMatch(
      html,
      /href="\/api\//,
      `${name} keeps a site-relative API link`,
    );
  }

  const expected = readNavigation();
  const settingsIndex = expected.pages.findIndex(
    (page) => page.path === "settings/index.md",
  );
  const apiIndex = expected.pages.findIndex(
    (page) => page.path === "contributing/api.md",
  );
  assert.ok(settingsIndex >= 0 && apiIndex >= 0);
  const settings = await zip
    .file(`OEBPS/chapter-${settingsIndex + 1}.xhtml`)
    .async("string");
  assert.match(settings, /Expand Me/);
  assert.match(settings, /settings-retention/);
  assert.doesNotMatch(settings, /<details>/);

  const apiChapter = await zip
    .file(`OEBPS/chapter-${apiIndex + 1}.xhtml`)
    .async("string");
  assert.match(
    apiChapter,
    /href="https:\/\/cadmus\.ogkevin\.nl\/en\/api\/cadmus_core\/api\/index\.html"/,
  );
});

test("javascript URLs are removed from EPUB chapters", async (t) => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-epub-urls-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  function write(path: string, content: string): void {
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, content);
  }
  write(
    join(root, "docs/src/navigation.json"),
    JSON.stringify({
      overview: { page: "index.md" },
      sections: [{ id: "userGuide", pages: [] }],
    }),
  );
  write(
    join(root, "docs/src/index.md"),
    [
      "# Title",
      "",
      "[bad](javascript:alert(1))",
      "",
      '<a href="javascript:alert(2)">raw</a>',
    ].join("\n"),
  );
  write(join(root, "CHANGELOG.md"), "# Changelog\n\nNotes.\n");
  write(
    join(root, "website/messages/en.json"),
    JSON.stringify({
      guide: { sections: { userGuide: "User Guide" }, pageLabels: {} },
      changelog: { title: "Changelog" },
    }),
  );
  const outputPath = join(root, "out.epub");
  await buildEpub({ repoRoot: root, outputPath });
  const zip = await JSZip.loadAsync(readFileSync(outputPath));
  for (const name of Object.keys(zip.files)) {
    if (!name.endsWith(".xhtml")) continue;
    const html = await zip.file(name).async("string");
    assert.doesNotMatch(html, /javascript:/i, `${name} keeps a javascript URL`);
  }
});
