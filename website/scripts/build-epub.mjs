#!/usr/bin/env node
import {
  existsSync,
  mkdirSync,
  readFileSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { decodeHTML } from "entities";
import { exportEpub, defaultEpubStyles } from "fumadocs-epub";
import JSZip from "jszip";
import { remark } from "remark";
import remarkGfm from "remark-gfm";
import {
  REPO_BLOB_URL,
  extractFirstH1,
  fallbackTitleForPath,
  includeSpecs,
  parseIncludeSpec,
  collectMermaidNodes,
  prepareMarkdown,
  resolveGuideLinkTarget,
  sanitizeAssetUrl,
  sanitizeLinkUrl,
  splitLinkTarget,
} from "../lib/guide/markdown.ts";
import { loadNavigation, slugForPath } from "../lib/guide/navigation.ts";

const __dirname = dirname(fileURLToPath(import.meta.url));
const websiteRoot = resolve(__dirname, "..");
const repoRoot = resolve(websiteRoot, "..");
const outputPath = join(
  repoRoot,
  "docs",
  "book",
  "epub",
  "Cadmus Documentation.epub",
);
const PUBLIC_SITE_URL = "https://cadmus.ogkevin.nl";
const PUBLIC_LOCALE = "en";

const CALLOUT_LABELS = {
  NOTE: "Note",
  TIP: "Tip",
  IMPORTANT: "Important",
  WARNING: "Warning",
  CAUTION: "Caution",
};

const EPUB_CSS = `${defaultEpubStyles}
.callout {
  margin: 1em 0;
  padding: 0.75em 1em;
  border-left: 4px solid #4b6fa8;
  background: #f3f6fb;
}
.callout-label {
  font-weight: bold;
}
.mermaid-diagram {
  margin: 1em auto;
  text-align: center;
}
`;

function escapeXml(value) {
  return String(value)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&apos;");
}

function escapeHtmlAttr(value) {
  return String(value)
    .replaceAll("&", "&amp;")
    .replaceAll('"', "&quot;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}

function normalizeSlashes(value) {
  return value.split(sep).join("/");
}

function hasScheme(url) {
  return /^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(url);
}

const INCLUDE_RE = /\{\{\s*#include\s+([^}]+?)\s*\}\}/g;

function rewriteRepoRelativeIncludes(raw, absolutePath, root) {
  return raw.replace(INCLUDE_RE, (match, rawSpec) => {
    const spec = parseIncludeSpec(rawSpec);
    if (existsSync(resolve(dirname(absolutePath), spec.path))) {
      return match;
    }
    let candidatePath = spec.path;
    let fromRepo = resolve(root, candidatePath);
    while (!existsSync(fromRepo) && candidatePath.startsWith("../")) {
      candidatePath = candidatePath.slice(3);
      fromRepo = resolve(root, candidatePath);
    }
    if (!existsSync(fromRepo)) {
      return match;
    }
    const relativePath = normalizeSlashes(
      relative(dirname(absolutePath), fromRepo),
    );
    const suffix = rawSpec.slice(spec.path.length);
    return match.replace(rawSpec, `${relativePath}${suffix}`);
  });
}

function collectIncludedPaths(raw, absolutePath) {
  const included = [];
  const seen = new Set([absolutePath]);
  function visit(text, file) {
    for (const spec of includeSpecs(text)) {
      const target = resolve(dirname(file), spec.path);
      if (seen.has(target)) {
        continue;
      }
      seen.add(target);
      included.push(target);
      if (existsSync(target)) {
        visit(readFileSync(target, "utf8"), target);
      }
    }
  }
  visit(raw, absolutePath);
  return included;
}

function loadNavigationTree(root) {
  const docsRoot = join(root, "docs", "src");
  const navigation = loadNavigation(join(docsRoot, "navigation.json"));
  const messages = JSON.parse(
    readFileSync(join(root, "website", "messages", "en.json"), "utf8"),
  );
  const sectionTitles = messages.guide?.sections ?? {};
  const pageLabels = messages.guide?.pageLabels ?? {};
  const changelogLabel = messages.changelog?.title || "Changelog";
  const ordered = [];
  const byPath = new Map();

  function buildNode(node, section) {
    const absolutePath = join(docsRoot, node.page);
    const raw = rewriteRepoRelativeIncludes(
      readFileSync(absolutePath, "utf8"),
      absolutePath,
      root,
    );
    const includedPaths = collectIncludedPaths(raw, absolutePath);
    const expanded = prepareMarkdown(raw, absolutePath, node.page);
    const { title, body } = extractFirstH1(
      expanded,
      fallbackTitleForPath(node.page),
    );
    const slug = slugForPath(node.page);
    const page = {
      sourcePath: node.page,
      absolutePath,
      title,
      data: { title },
      body,
      section,
      locale: PUBLIC_LOCALE,
      slug,
      url: `/${PUBLIC_LOCALE}/guide/${slug.length > 0 ? `${slug.join("/")}/` : ""}`,
      includedPaths,
    };
    ordered.push(page);
    byPath.set(node.page, page);
    let label = title;
    if (node.label !== undefined) {
      const resolved = pageLabels[node.label];
      if (typeof resolved !== "string" || resolved.length === 0) {
        throw new Error(
          `Missing English page label guide.pageLabels.${node.label}`,
        );
      }
      label = resolved;
    }
    const tocNode = {
      label,
      page,
      children: node.children.map((child) => buildNode(child, section)),
    };
    return tocNode;
  }

  const rootNodes = [buildNode(navigation.overview, "overview")];
  const sectionNodes = [];
  for (const section of navigation.sections) {
    const title = sectionTitles[section.id];
    if (typeof title !== "string" || title.length === 0) {
      throw new Error(
        `Missing English section title for guide.sections.${section.id}`,
      );
    }
    const children = section.pages.map((node) => buildNode(node, section.id));
    sectionNodes.push({ title, children });

    if (section.id === "userGuide" && !byPath.has("CHANGELOG.md")) {
      const changelogPath = join(root, "CHANGELOG.md");
      if (!existsSync(changelogPath)) {
        throw new Error(`Missing root changelog: ${changelogPath}`);
      }
      const { title: changelogTitle, body } = extractFirstH1(
        readFileSync(changelogPath, "utf8"),
        "Changelog",
      );
      const slug = slugForPath("CHANGELOG.md");
      const page = {
        sourcePath: "CHANGELOG.md",
        absolutePath: changelogPath,
        title: changelogTitle,
        data: { title: changelogTitle },
        body,
        section: "userGuide",
        locale: PUBLIC_LOCALE,
        slug,
        url: `/${PUBLIC_LOCALE}/guide/${slug.length > 0 ? `${slug.join("/")}/` : ""}`,
        includedPaths: [],
      };
      ordered.push(page);
      byPath.set(page.sourcePath, page);
      children.push({ label: changelogLabel, page, children: [] });
    }
  }
  if (!byPath.has("CHANGELOG.md")) {
    throw new Error(
      "docs/src/navigation.json has no userGuide section for the changelog",
    );
  }
  return { ordered, byPath, rootNodes, sectionNodes };
}

function lineTransform(text, transformLine) {
  let inFence = false;
  let fenceChar = "";
  let fenceLength = 0;
  const lines = text.split("\n");
  const output = [];
  for (const line of lines) {
    const fence = /^\s{0,3}(`{3,}|~{3,})/.exec(line);
    if (!inFence && fence) {
      inFence = true;
      fenceChar = fence[1][0];
      fenceLength = fence[1].length;
      output.push(line);
      continue;
    }
    if (inFence) {
      if (
        fence &&
        fence[1][0] === fenceChar &&
        fence[1].length >= fenceLength &&
        /^\s{0,3}[`~]+\s*$/.test(line)
      ) {
        inFence = false;
      }
      output.push(line);
      continue;
    }
    const transformed = transformLine(line);
    if (Array.isArray(transformed)) {
      output.push(...transformed);
    } else {
      output.push(transformed);
    }
  }
  return output.join("\n");
}

function prepareBody(body) {
  let result = body.replace(
    /<details>\s*<summary>([\s\S]*?)<\/summary>\s*/gi,
    (_match, summary) => `**${summary.trim()}**\n\n`,
  );
  result = result.replace(/<\/details>\s*/gi, "");
  result = lineTransform(result, (line) => {
    const match =
      /^(\s*)>\s*\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]\s*(.*)$/i.exec(line);
    if (!match) {
      return line;
    }
    const [, indent, kind, rest] = match;
    const label = CALLOUT_LABELS[kind.toUpperCase()] ?? "Note";
    if (rest.trim().length > 0) {
      return `${indent}> **${label}:** ${rest.trim()}`;
    }
    return [`${indent}> **${label}**`, `${indent}>`];
  });
  return result;
}

function resolveLocalPath(page, rawPath) {
  let decoded = rawPath;
  try {
    decoded = decodeURIComponent(rawPath);
  } catch {
    decoded = rawPath;
  }
  const primary = resolve(dirname(page.absolutePath), decoded);
  if (existsSync(primary)) {
    return primary;
  }
  for (const included of page.includedPaths ?? []) {
    const candidate = resolve(dirname(included), decoded);
    if (existsSync(candidate)) {
      return candidate;
    }
  }
  return primary;
}

function rewriteLinkTarget(page, rawUrl, chapterNames, root) {
  if (!rawUrl) {
    return rawUrl;
  }
  if (!sanitizeLinkUrl(rawUrl)) {
    return "";
  }
  if (rawUrl.startsWith("#") || hasScheme(rawUrl)) {
    return rawUrl;
  }
  if (rawUrl.startsWith("/api/")) {
    return `${PUBLIC_SITE_URL}/${PUBLIC_LOCALE}${rawUrl}`;
  }
  if (rawUrl.startsWith("/")) {
    return `${PUBLIC_SITE_URL}${rawUrl}`;
  }
  const { path, query, hash } = splitLinkTarget(rawUrl);
  if (!path) {
    return rawUrl;
  }
  const target = resolveGuideLinkTarget(rawUrl, {
    docsRoot: join(root, "docs", "src"),
    sourcePath: page.sourcePath,
    locale: PUBLIC_LOCALE,
    basePath: "",
    assetPrefix: "",
    repoRoot: root,
    includedPaths: page.includedPaths,
  });
  if (!target) {
    throw new Error(
      `Unresolved internal link in ${page.sourcePath}: ${rawUrl}`,
    );
  }
  if (statSync(target.absolute).isDirectory()) {
    throw new Error(
      `Internal link points to a directory in ${page.sourcePath}: ${rawUrl}`,
    );
  }
  if (target.docsRelative) {
    if (!target.docsRelative.endsWith(".md")) {
      return `${REPO_BLOB_URL}/docs/src/${target.docsRelative}${query}${hash}`;
    }
    const chapter = chapterNames.get(target.docsRelative);
    if (!chapter) {
      throw new Error(
        `Internal link in ${page.sourcePath} points to a page that is not in docs/src/navigation.json: ${rawUrl}`,
      );
    }
    return `${chapter}${query}${hash}`;
  }
  return target.rewritten;
}

function resolveImageTarget(page, rawSrc) {
  if (!rawSrc) {
    return rawSrc;
  }
  if (!sanitizeAssetUrl(rawSrc)) {
    return "";
  }
  if (rawSrc.startsWith("data:") || hasScheme(rawSrc)) {
    return rawSrc;
  }
  const { path: rawPath } = splitLinkTarget(rawSrc);
  if (!rawPath) {
    return rawSrc;
  }
  const targetAbs = resolveLocalPath(page, rawPath);
  if (!existsSync(targetAbs) || statSync(targetAbs).isDirectory()) {
    throw new Error(`Unresolved image in ${page.sourcePath}: ${rawSrc}`);
  }
  return pathToFileURL(targetAbs).href;
}

function rewriteHtmlNode(page, html, chapterNames, root) {
  return html
    .replace(/(\bhref=)(["'])(.*?)\2/g, (_match, prefix, quote, url) => {
      const decoded = decodeHTML(url);
      const rewritten = rewriteLinkTarget(page, decoded, chapterNames, root);
      return `${prefix}${quote}${escapeHtmlAttr(rewritten)}${quote}`;
    })
    .replace(/(\bsrc=)(["'])(.*?)\2/g, (_match, prefix, quote, url) => {
      const decoded = decodeHTML(url);
      const rewritten = resolveImageTarget(page, decoded);
      return `${prefix}${quote}${escapeHtmlAttr(rewritten)}${quote}`;
    });
}

function walkMdast(node, visitor) {
  visitor(node);
  if (Array.isArray(node.children)) {
    for (const child of node.children) {
      walkMdast(child, visitor);
    }
  }
}

async function loadDiagramRenderer() {
  const modulePath = join(websiteRoot, "scripts", "build-guide-diagrams.mjs");
  if (!existsSync(modulePath)) {
    throw new Error(
      `Shared Mermaid pre-render script not found: ${modulePath}`,
    );
  }
  const diagramsModule = await import(pathToFileURL(modulePath).href);
  if (
    typeof diagramsModule.diagramId !== "function" ||
    typeof diagramsModule.renderDiagramPng !== "function" ||
    typeof diagramsModule.guideDiagramPath !== "function"
  ) {
    throw new Error(
      "build-guide-diagrams.mjs must export diagramId, guideDiagramPath and renderDiagramPng",
    );
  }
  return diagramsModule;
}

async function transformPage(
  page,
  { chapterNames, diagrams, mermaidStats, root },
) {
  const prepared = prepareBody(page.body);
  const processor = remark().use(remarkGfm);
  const tree = processor.parse(prepared);
  const mermaidNodes = collectMermaidNodes(tree);
  mermaidStats.found += mermaidNodes.length;

  walkMdast(tree, (node) => {
    if (node.type === "link" && typeof node.url === "string") {
      node.url = rewriteLinkTarget(page, node.url, chapterNames, root);
    } else if (node.type === "image" && typeof node.url === "string") {
      node.url = resolveImageTarget(page, node.url);
    } else if (node.type === "html" && typeof node.value === "string") {
      node.value = rewriteHtmlNode(page, node.value, chapterNames, root);
    }
  });

  for (const node of mermaidNodes) {
    const code = node.value;
    if (!code.trim()) {
      throw new Error(`Empty Mermaid diagram in ${page.sourcePath}`);
    }
    const imagePath = await diagrams.renderDiagramPng(code, "light");
    if (!imagePath || !existsSync(imagePath)) {
      throw new Error(
        `Mermaid diagram in ${page.sourcePath} did not produce a PNG`,
      );
    }
    node.type = "html";
    node.value = `<img src="${escapeHtmlAttr(
      pathToFileURL(resolve(imagePath)).href,
    )}" alt="Mermaid diagram" class="mermaid-diagram" />`;
    delete node.lang;
    delete node.meta;
    delete node.phase;
    mermaidStats.rendered += 1;
  }

  return processor.stringify(tree);
}

function chapterFilename(index) {
  return `chapter-${index + 1}.xhtml`;
}

function buildPageTree(book) {
  function pageNode(page) {
    return {
      type: "page",
      name: page.title,
      url: page.url,
      page,
    };
  }
  function fromTocNode(node) {
    const entry = pageNode(node.page);
    if (node.children.length === 0) {
      return entry;
    }
    return {
      type: "folder",
      name: node.page.title,
      index: entry,
      children: node.children.map(fromTocNode),
    };
  }
  const children = [
    ...book.rootNodes.map(fromTocNode),
    ...book.sectionNodes.map((section) => ({
      type: "folder",
      name: section.title,
      children: section.children.map(fromTocNode),
    })),
  ];
  return { type: "root", name: "Cadmus Documentation", children };
}

function tocHtmlEntries(sectionNodes, chapterNames) {
  function entryFor(node) {
    const page = node.page;
    const href = chapterNames.get(page.sourcePath);
    const children = node.children.map(entryFor).join("");
    return `<li><a href="${escapeXml(href)}">${escapeXml(node.label)}</a>${
      children ? `<ol>${children}</ol>` : ""
    }</li>`;
  }
  const root = sectionNodes.rootNodes.map(entryFor).join("");
  const sections = sectionNodes.sectionNodes
    .map((section) => {
      const children = section.children.map(entryFor).join("");
      return `<li><span>${escapeXml(section.title)}</span><ol>${children}</ol></li>`;
    })
    .join("");
  return `${root}${sections}`;
}

function firstHrefForNode(node, chapterNames) {
  if (node.page) {
    return chapterNames.get(node.page.sourcePath);
  }
  for (const child of node.children) {
    const href = firstHrefForNode(child, chapterNames);
    if (href) {
      return href;
    }
  }
  return undefined;
}

function buildTocXhtml(book, chapterNames) {
  const entries = {
    rootNodes: book.rootNodes,
    sectionNodes: book.sectionNodes,
  };
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="${PUBLIC_LOCALE}" lang="${PUBLIC_LOCALE}">
<head>
  <title>Table of Contents</title>
  <meta charset="UTF-8" />
  <link rel="stylesheet" type="text/css" href="style.css" />
</head>
<body>
  <h1 class="h1">Table of Contents</h1>
  <nav id="toc" epub:type="toc">
    <ol>${tocHtmlEntries(entries, chapterNames)}</ol>
  </nav>
</body>
</html>
`;
}

function buildTocNcx(book, chapterNames) {
  let playOrder = 0;
  function navPointFor(node, label = node.label) {
    const href = chapterNames.get(node.page.sourcePath);
    playOrder += 1;
    const order = playOrder;
    const children = node.children.map((child) => navPointFor(child)).join("");
    return `<navPoint id="navPoint-${order}" playOrder="${order}"><navLabel><text>${escapeXml(
      label,
    )}</text></navLabel><content src="${escapeXml(href)}"/>${children}</navPoint>`;
  }
  const rootPoints = book.rootNodes.map((node) => navPointFor(node));
  const sectionPoints = book.sectionNodes.map((section) => {
    const firstHref = section.children
      .map((node) => firstHrefForNode(node, chapterNames))
      .find(Boolean);
    playOrder += 1;
    const order = playOrder;
    const children = section.children.map((node) => navPointFor(node)).join("");
    return `<navPoint id="navPoint-${order}" playOrder="${order}"><navLabel><text>${escapeXml(
      section.title,
    )}</text></navLabel><content src="${escapeXml(firstHref ?? "")}"/>${children}</navPoint>`;
  });
  return `<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head>
    <meta name="dtb:uid" content="cadmus-documentation"/>
    <meta name="dtb:generator" content="cadmus docs build"/>
    <meta name="dtb:depth" content="4"/>
    <meta name="dtb:totalPageCount" content="0"/>
    <meta name="dtb:maxPageNumber" content="0"/>
  </head>
  <docTitle><text>Cadmus Documentation</text></docTitle>
  <navMap>${rootPoints.join("")}${sectionPoints.join("")}</navMap>
</ncx>
`;
}

function normalizeXhtmlEntities(html) {
  return html.replace(/&([a-zA-Z][a-zA-Z0-9]+);/g, (match, name) => {
    if (
      name === "amp" ||
      name === "lt" ||
      name === "gt" ||
      name === "quot" ||
      name === "apos"
    ) {
      return match;
    }
    const decoded = decodeHTML(match);
    if (decoded === match) {
      return match;
    }
    return decoded
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;");
  });
}

function validateXhtml(fileName, text) {
  const sax = createRequire(import.meta.url)("sax");
  const parser = sax.parser(true, { xmlns: false, lowercase: false });
  const errors = [];
  parser.onerror = (error) => {
    errors.push(error.message);
  };
  parser.write(text).close();
  if (errors.length > 0) {
    throw new Error(
      `Invalid XHTML in ${fileName}: ${errors.slice(0, 3).join("; ")}`,
    );
  }
  return text;
}

function stripCode(html) {
  return html
    .replace(/<pre\b[\s\S]*?<\/pre>/gi, "")
    .replace(/<code\b[\s\S]*?<\/code>/gi, "");
}

async function validateEpubArchive(zip, sourceMermaidCount) {
  const entries = Object.keys(zip.files);
  const idsByFile = new Map();
  const xhtmlFiles = entries.filter(
    (name) => name.endsWith(".xhtml") || name.endsWith(".html"),
  );

  for (const name of xhtmlFiles) {
    const text = await zip.file(name).async("string");
    validateXhtml(name, text);
    const prose = stripCode(text);
    if (
      prose.includes("[!NOTE]") ||
      prose.includes("[!TIP]") ||
      prose.includes("[!WARNING]") ||
      prose.includes("[!IMPORTANT]") ||
      prose.includes("[!CAUTION]")
    ) {
      throw new Error(`Literal callout marker left in ${name}`);
    }
    if (prose.includes("{{#include") || prose.includes("{{ #include")) {
      throw new Error(`Unresolved include left in ${name}`);
    }
    if (/```mermaid|language-mermaid/.test(prose)) {
      throw new Error(`Unrendered Mermaid block left in ${name}`);
    }
    const ids = new Set();
    for (const match of text.matchAll(/\b(?:id|name)="([^"]+)"/g)) {
      ids.add(match[1]);
    }
    idsByFile.set(name, ids);
  }

  let diagramCount = 0;
  for (const name of xhtmlFiles) {
    const text = await zip.file(name).async("string");
    diagramCount += (text.match(/class="mermaid-diagram"/g) ?? []).length;
    for (const match of stripCode(text).matchAll(/\b(?:href|src)="([^"]*)"/g)) {
      const raw = decodeHTML(match[1]);
      if (!raw || raw.startsWith("#")) {
        if (raw.startsWith("#") && raw.length > 1) {
          const id = decodeURIComponent(raw.slice(1));
          if (!idsByFile.get(name).has(id)) {
            throw new Error(`Broken fragment link in ${name}: ${raw}`);
          }
        }
        continue;
      }
      if (hasScheme(raw) || raw.startsWith("//")) {
        if (raw.startsWith("file:")) {
          throw new Error(`Unembedded local file URL in ${name}: ${raw}`);
        }
        continue;
      }
      const { path, hash } = splitLinkTarget(raw);
      const target = normalizeSlashes(
        resolve("/", dirname(name) === "." ? "" : dirname(name), path).slice(1),
      );
      if (!zip.file(target)) {
        throw new Error(`Broken internal reference in ${name}: ${raw}`);
      }
      if (hash.length > 1) {
        const id = decodeURIComponent(hash.slice(1));
        if (!idsByFile.get(target)?.has(id)) {
          throw new Error(`Broken fragment link in ${name}: ${raw}`);
        }
      }
    }
  }
  if (diagramCount !== sourceMermaidCount) {
    throw new Error(
      `Expected ${sourceMermaidCount} Mermaid PNG diagrams in the EPUB, found ${diagramCount}`,
    );
  }
}

async function postprocessEpub(buffer, book, chapterNames) {
  const zip = await JSZip.loadAsync(buffer);
  const tocXhtml = buildTocXhtml(book, chapterNames);
  const tocNcx = buildTocNcx(book, chapterNames);
  validateXhtml("OEBPS/toc.xhtml", tocXhtml);
  validateXhtml("OEBPS/toc.ncx", tocNcx);

  const names = Object.keys(zip.files);
  const out = new JSZip();
  for (const name of names) {
    if (zip.files[name].dir) {
      out.folder(name);
      continue;
    }
    const file = zip.file(name);
    if (name === "mimetype") {
      out.file(name, await file.async("nodebuffer"), {
        compression: "STORE",
      });
    } else if (name === "OEBPS/toc.xhtml") {
      out.file(name, tocXhtml, { compression: "DEFLATE" });
    } else if (name === "OEBPS/toc.ncx") {
      out.file(name, tocNcx, { compression: "DEFLATE" });
    } else if (name.endsWith(".xhtml") || name.endsWith(".html")) {
      const text = normalizeXhtmlEntities(await file.async("string"));
      out.file(name, text, { compression: "DEFLATE" });
    } else {
      out.file(name, await file.async("nodebuffer"), {
        compression: "DEFLATE",
      });
    }
  }
  await validateEpubArchive(out, book.mermaidTotal);
  return out.generateAsync({
    type: "nodebuffer",
    compression: "DEFLATE",
    compressionOptions: { level: 9 },
  });
}

export async function buildEpub(options = {}) {
  const root = options.repoRoot ?? repoRoot;
  const docsSourceRoot = join(root, "docs", "src");
  if (!existsSync(join(docsSourceRoot, "navigation.json"))) {
    throw new Error(`Missing docs/src/navigation.json in ${docsSourceRoot}`);
  }
  const book = loadNavigationTree(root);
  const chapterNames = new Map(
    book.ordered.map((page, index) => [
      page.sourcePath,
      chapterFilename(index),
    ]),
  );
  const diagrams = await loadDiagramRenderer();
  const mermaidStats = { found: 0, rendered: 0 };
  const markdownByPage = new Map();
  for (const page of book.ordered) {
    const markdown = await transformPage(page, {
      chapterNames,
      diagrams,
      mermaidStats,
      root,
    });
    markdownByPage.set(page, markdown);
  }
  book.mermaidTotal = mermaidStats.found;
  if (mermaidStats.rendered !== mermaidStats.found) {
    throw new Error(
      `Rendered ${mermaidStats.rendered} Mermaid diagrams, found ${mermaidStats.found} fences`,
    );
  }

  const source = {
    getPages: () => book.ordered,
    getPageTree: () => buildPageTree(book),
    getNodePage: (node) => node.page,
    resolveHref: (href) => href ?? "",
    getPageByHref: () => undefined,
    getPage: (slug) => {
      const key = Array.isArray(slug) ? slug.join("/") : String(slug);
      return book.ordered.find((page) => page.slug.join("/") === key);
    },
  };

  const buffer = await exportEpub({
    source,
    title: "Cadmus Documentation",
    author: "Cadmus Contributors",
    language: PUBLIC_LOCALE,
    publisher: "Cadmus",
    publicDir: join(websiteRoot, "public"),
    css: EPUB_CSS,
    getMarkdown: (page) => markdownByPage.get(page),
  });

  const finalBuffer = await postprocessEpub(buffer, book, chapterNames);
  const target = options.outputPath ?? outputPath;
  mkdirSync(dirname(target), { recursive: true });
  writeFileSync(target, finalBuffer);
  return { path: target, bytes: finalBuffer.length };
}

const isMain =
  process.argv[1] &&
  pathToFileURL(resolve(process.argv[1])).href === import.meta.url;

if (isMain) {
  const startedAt = Date.now();
  const result = await buildEpub();
  const elapsed = ((Date.now() - startedAt) / 1000).toFixed(1);
  console.log(
    `Built ${result.path} (${(result.bytes / 1024).toFixed(0)} KiB) in ${elapsed}s`,
  );
}
