import { existsSync, readFileSync } from "node:fs";
import {
  dirname,
  isAbsolute,
  join,
  posix,
  relative,
  resolve,
  sep,
} from "node:path";
import { remark } from "remark";
import remarkGfm from "remark-gfm";
import type { GuideLocale } from "./types.ts";

const INCLUDE_RE = /(?<!\\)\{\{\s*#include\s+([^}]+?)\s*\}\}/g;
export const REPO_BLOB_URL = "https://github.com/OGKevin/cadmus/blob/master";

export type IncludeSpec = {
  path: string;
  start?: number;
  end?: number;
};

export function parseIncludeSpec(rawSpec: string): IncludeSpec {
  const spec = rawSpec.trim();
  const parts = spec.split(":");
  const last = parts[parts.length - 1] ?? "";
  const secondLast = parts[parts.length - 2] ?? "";
  if (parts.length >= 3 && /^\d*$/.test(last) && /^\d*$/.test(secondLast)) {
    const pathPart = parts.slice(0, -2).join(":");
    if (pathPart.length > 0) {
      return {
        path: pathPart,
        start: secondLast.length > 0 ? Number(secondLast) : 1,
        end: last.length > 0 ? Number(last) : undefined,
      };
    }
  }
  const singleRange = /^(.*):(\d+)$/.exec(spec);
  if (singleRange) {
    return { path: singleRange[1] ?? spec, start: Number(singleRange[2]) };
  }
  return { path: spec };
}

export function includeSpecs(markdown: string): IncludeSpec[] {
  const specs: IncludeSpec[] = [];
  INCLUDE_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = INCLUDE_RE.exec(markdown)) !== null) {
    specs.push(parseIncludeSpec(match[1] ?? ""));
  }
  return specs;
}

function sameIncludes(a: IncludeSpec[], b: IncludeSpec[]): boolean {
  return (
    a.length === b.length &&
    a.every((spec, index) => {
      const other = b[index];
      return (
        other !== undefined &&
        spec.path === other.path &&
        spec.start === other.start &&
        spec.end === other.end
      );
    })
  );
}

function sliceLines(content: string, start?: number, end?: number): string {
  if (start === undefined && end === undefined) {
    return content;
  }
  const lines = content.split(/\r?\n/);
  const from = Math.max(1, start ?? 1);
  const to = end ?? lines.length;
  return lines.slice(from - 1, to).join("\n");
}

function expandText(
  text: string,
  currentFile: string,
  pagePath: string,
  stack: string[],
): string {
  const currentDir = dirname(currentFile);
  INCLUDE_RE.lastIndex = 0;
  return text.replace(INCLUDE_RE, (_match, rawSpec: string): string => {
    const spec = parseIncludeSpec(rawSpec);
    const target = resolve(currentDir, spec.path);
    if (stack.includes(target)) {
      throw new Error(
        `Circular include in ${pagePath}: ${[...stack, target].join(" -> ")}`,
      );
    }
    if (!existsSync(target)) {
      throw new Error(`Missing include in ${pagePath}: ${spec.path}`);
    }
    const expanded = expandText(
      sliceLines(readFileSync(target, "utf8"), spec.start, spec.end),
      target,
      pagePath,
      [...stack, target],
    );
    return expanded.replace(/\r?\n$/, "");
  });
}

export function stripHtmlComments(value: string): string {
  const output: string[] = [];
  let inComment = false;
  let dashes = 0;
  for (let index = 0; index < value.length; index += 1) {
    const char = value[index] ?? "";
    if (inComment) {
      if (char === "-") {
        dashes += 1;
      } else if (char === ">" && dashes >= 2) {
        inComment = false;
        dashes = 0;
      } else {
        dashes = 0;
      }
      continue;
    }
    output.push(char);
    const length = output.length;
    if (
      char === "-" &&
      length >= 4 &&
      output[length - 2] === "-" &&
      output[length - 3] === "!" &&
      output[length - 4] === "<"
    ) {
      output.length -= 4;
      inComment = true;
      dashes = 0;
    }
  }
  return output.join("");
}

function stripCommentsOutsideInlineCode(value: string): string {
  let result = "";
  let cursor = 0;
  while (cursor < value.length) {
    const tick = value.indexOf("`", cursor);
    if (tick === -1) {
      result += stripHtmlComments(value.slice(cursor));
      break;
    }
    let runEnd = tick;
    while (value[runEnd] === "`") {
      runEnd += 1;
    }
    const runLength = runEnd - tick;
    let closeIndex = -1;
    let search = runEnd;
    while (search < value.length) {
      const next = value.indexOf("`", search);
      if (next === -1) {
        break;
      }
      let nextEnd = next;
      while (value[nextEnd] === "`") {
        nextEnd += 1;
      }
      if (nextEnd - next === runLength) {
        closeIndex = next;
        break;
      }
      search = nextEnd;
    }
    if (closeIndex === -1) {
      result += stripHtmlComments(value.slice(cursor, runEnd));
      cursor = runEnd;
      continue;
    }
    const end = closeIndex + runLength;
    result += stripHtmlComments(value.slice(cursor, tick));
    result += value.slice(tick, end);
    cursor = end;
  }
  return result;
}

function stripHtmlCommentsOutsideCode(markdown: string): string {
  const lines = markdown.split("\n");
  const inFence = new Set<number>();
  for (const fence of fenceBlocks(markdown)) {
    for (let line = fence.start; line <= fence.end; line += 1) {
      inFence.add(line);
    }
  }
  const output: string[] = [];
  let index = 0;
  while (index < lines.length) {
    if (inFence.has(index)) {
      output.push(lines[index] ?? "");
      index += 1;
      continue;
    }
    const start = index;
    while (index < lines.length && !inFence.has(index)) {
      index += 1;
    }
    output.push(
      stripCommentsOutsideInlineCode(lines.slice(start, index).join("\n")),
    );
  }
  return output.join("\n");
}

const LINK_SCHEMES: Readonly<Record<string, true>> = {
  http: true,
  https: true,
  mailto: true,
};
const ASSET_SCHEMES: Readonly<Record<string, true>> = {
  http: true,
  https: true,
};
const URL_SCHEME_RE = /^([a-z][a-z0-9+.-]*):/;

function sanitizeUrl(
  url: string,
  allowedSchemes: Readonly<Record<string, true>>,
  allowDataImage: boolean,
): string {
  const normalized = url.replace(/[\u0000-\u0020]+/g, "").toLowerCase();
  const scheme = URL_SCHEME_RE.exec(normalized)?.[1];
  if (scheme === undefined) {
    return url;
  }
  if (Object.hasOwn(allowedSchemes, scheme)) {
    return url;
  }
  if (
    allowDataImage &&
    scheme === "data" &&
    normalized.startsWith("data:image/")
  ) {
    return url;
  }
  return "";
}

export function sanitizeLinkUrl(url: string): string {
  return sanitizeUrl(url, LINK_SCHEMES, false);
}

export function sanitizeAssetUrl(url: string): string {
  return sanitizeUrl(url, ASSET_SCHEMES, true);
}

export function prepareMarkdown(
  text: string,
  baseFile: string,
  pagePath: string,
): string {
  const expanded = expandText(text, baseFile, pagePath, [baseFile])
    .replace(/\\(\{\{\s*#include)/g, "$1")
    .replace(/\r\n/g, "\n");
  return stripHtmlCommentsOutsideCode(expanded);
}

export type MermaidCodeNode = {
  type: string;
  lang?: string | null;
  value?: string;
  children?: MermaidCodeNode[];
};

export function collectMermaidNodes(tree: unknown): MermaidCodeNode[] {
  const found: MermaidCodeNode[] = [];
  function visit(node: unknown) {
    const candidate = node as MermaidCodeNode;
    if (candidate.type === "code" && candidate.lang === "mermaid") {
      found.push(candidate);
    }
    if (Array.isArray(candidate.children)) {
      for (const child of candidate.children) {
        visit(child);
      }
    }
  }
  visit(tree);
  return found;
}

function plainInlineTitle(raw: string): string {
  return raw
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/\*([^*]+)\*/g, "$1")
    .trim();
}

export function fallbackTitleForPath(sourcePath: string): string {
  const parts = sourcePath.split("/");
  const base = parts[parts.length - 1] ?? sourcePath;
  const withoutExtension = base.replace(/\.md$/, "");
  const name =
    withoutExtension === "index"
      ? (parts[parts.length - 2] ?? "Docs")
      : withoutExtension;
  return name.charAt(0).toUpperCase() + name.slice(1).replaceAll("-", " ");
}

export function extractFirstH1(
  markdown: string,
  fallbackTitle: string,
): { title: string; body: string } {
  const lines = markdown.split("\n");
  let inFence = false;
  let fenceChar = "";
  let fenceLength = 0;

  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index] ?? "";
    const fence = /^\s{0,3}(`{3,}|~{3,})/.exec(line);
    if (!inFence && fence) {
      inFence = true;
      fenceChar = fence[1]?.[0] ?? "`";
      fenceLength = fence[1]?.length ?? 3;
      continue;
    }
    if (inFence) {
      if (
        fence &&
        fence[1]?.[0] === fenceChar &&
        (fence[1]?.length ?? 0) >= fenceLength &&
        /^\s{0,3}[`~]+\s*$/.test(line)
      ) {
        inFence = false;
      }
      continue;
    }
    const heading = /^#\s+(.+?)\s*#*\s*$/.exec(line);
    if (heading) {
      const title = plainInlineTitle(heading[1] ?? "") || fallbackTitle;
      return {
        title,
        body: [...lines.slice(0, index), ...lines.slice(index + 1)].join("\n"),
      };
    }
  }

  return { title: fallbackTitle, body: markdown };
}

export type Fence = {
  start: number;
  end: number;
  info: string;
  lines: string[];
};

function escapePattern(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function fenceBlocks(markdown: string): Fence[] {
  const lines = markdown.split("\n");
  const fences: Fence[] = [];
  let index = 0;
  while (index < lines.length) {
    const opening = /^([ \t>]*)(`{3,}|~{3,})(.*)$/.exec(lines[index] ?? "");
    if (!opening) {
      index += 1;
      continue;
    }
    const prefix = opening[1] ?? "";
    const marker = opening[2] ?? "";
    const closing = new RegExp(
      `^${escapePattern(prefix)}${escapePattern(marker[0] ?? "`")}{${marker.length},}[ \\t]*$`,
    );
    let end = index + 1;
    while (end < lines.length && !closing.test(lines[end] ?? "")) {
      end += 1;
    }
    if (end >= lines.length) {
      index += 1;
      continue;
    }
    fences.push({
      start: index,
      end,
      info: (opening[3] ?? "").trim(),
      lines: lines.slice(index, end + 1),
    });
    index = end + 1;
  }
  return fences;
}

function normalizeProse(text: string): string {
  return stripHtmlComments(text.replace(/```[\s\S]*?```/g, ""))
    .replace(/^\s*>\s?/gm, "")
    .replace(/^\s{0,3}#{1,6}\s+/gm, "")
    .replace(/^\s*(?:[-*+]|\d+\.)\s+/gm, "")
    .replace(/\\([\\`*_{}[\]()#+\-.!>])/g, "$1")
    .replace(/\|/g, " ")
    .replace(/[*_`]/g, "")
    .replace(/\s+/g, " ")
    .trim();
}
export type MarkdownSource = {
  text: string;
  translated: boolean;
  warning?: string;
};

export function selectMarkdownSource(options: {
  sourcePath: string;
  locale: GuideLocale;
  englishPath: string;
  i18nRoot: string;
}): MarkdownSource {
  const { sourcePath, locale, englishPath, i18nRoot } = options;
  const english = readFileSync(englishPath, "utf8");
  if (locale === "en") {
    return { text: english, translated: true };
  }

  const translatedPath = join(i18nRoot, locale, sourcePath);
  if (!existsSync(translatedPath)) {
    return { text: english, translated: false };
  }

  const translated = readFileSync(translatedPath, "utf8");
  if (!sameIncludes(includeSpecs(english), includeSpecs(translated))) {
    return {
      text: english,
      translated: false,
      warning: `Translated page ${sourcePath} (${locale}) has different include lines; showing English.`,
    };
  }
  if (normalizeProse(translated) === normalizeProse(english)) {
    return { text: english, translated: false };
  }
  return { text: translated, translated: true };
}

type HeadingLine = {
  index: number;
  level: number;
  custom?: string;
};

function headingLines(markdown: string): HeadingLine[] {
  const lines = markdown.split("\n");
  const inFence = new Set<number>();
  for (const fence of fenceBlocks(markdown)) {
    for (let line = fence.start; line <= fence.end; line += 1) {
      inFence.add(line);
    }
  }
  const headings: HeadingLine[] = [];
  for (let index = 0; index < lines.length; index += 1) {
    if (inFence.has(index)) continue;
    const match = /^[ \t]*#{1,6}[ \t]+(.+?)[ \t]*$/.exec(lines[index] ?? "");
    if (!match) continue;
    const text = match[1] ?? "";
    const custom =
      /\[#([^\]]+)\][ \t]*$/.exec(text)?.[1] ??
      /\{#([^\}]+)\}[ \t]*$/.exec(text)?.[1];
    const level = /^[ \t]*(#{1,6})/.exec(lines[index] ?? "")?.[1]?.length ?? 0;
    headings.push({ index, level, custom });
  }
  return headings;
}

export function withEnglishHeadingIds(
  markdown: string,
  englishIds: readonly string[],
  englishLevels: readonly number[],
): string | undefined {
  const headings = headingLines(markdown);
  if (headings[0]?.level === 1) headings.shift();
  if (
    headings.length !== englishIds.length ||
    headings.some((heading, index) => heading.level !== englishLevels[index])
  ) {
    return undefined;
  }
  const lines = markdown.split("\n");
  for (let index = 0; index < headings.length; index += 1) {
    const heading = headings[index];
    if (!heading) continue;
    const id = englishIds[index];
    if (!id) return undefined;
    const line = lines[heading.index] ?? "";
    const base = line
      .replace(/[ \t]*\[#[^\]]+\][ \t]*$/, "")
      .replace(/[ \t]*\{#[^}]+\}[ \t]*$/, "");
    lines[heading.index] = `${base} [#${id}]`;
  }
  return lines.join("\n");
}

export type LinkRewriteOptions = {
  docsRoot: string;
  sourcePath: string;
  locale: GuideLocale;
  basePath: string;
  assetPrefix: string;
  repoRoot?: string;
  includedPaths?: readonly string[];
};

function hasScheme(href: string): boolean {
  return /^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(href);
}

export function splitLinkTarget(url: string): {
  path: string;
  query: string;
  hash: string;
} {
  const hashIndex = url.indexOf("#");
  const hash = hashIndex === -1 ? "" : url.slice(hashIndex);
  const beforeHash = hashIndex === -1 ? url : url.slice(0, hashIndex);
  const queryIndex = beforeHash.indexOf("?");
  const query = queryIndex === -1 ? "" : beforeHash.slice(queryIndex);
  const path = queryIndex === -1 ? beforeHash : beforeHash.slice(0, queryIndex);
  return { path, query, hash };
}

function relativePosix(parent: string, child: string): string | undefined {
  const result = relative(parent, child);
  return result.startsWith("..") || isAbsolute(result)
    ? undefined
    : result.split(sep).join("/");
}

export type GuideLinkTarget = {
  absolute: string;
  docsRelative?: string;
  repoRelative?: string;
  rewritten: string;
};

export function resolveGuideLinkTarget(
  href: string,
  options: LinkRewriteOptions,
): GuideLinkTarget | undefined {
  if (
    !href ||
    href.startsWith("#") ||
    href.startsWith("/") ||
    hasScheme(href)
  ) {
    return undefined;
  }
  const { path, query, hash } = splitLinkTarget(href);
  if (!path) {
    return undefined;
  }
  let decoded = path;
  try {
    decoded = decodeURIComponent(path);
  } catch {
    decoded = path;
  }
  const primary = resolve(
    dirname(join(options.docsRoot, options.sourcePath)),
    decoded,
  );
  let absolute = existsSync(primary) ? primary : undefined;
  if (!absolute) {
    for (const included of options.includedPaths ?? []) {
      const candidate = resolve(dirname(included), decoded);
      if (existsSync(candidate)) {
        absolute = candidate;
        break;
      }
    }
  }
  if (!absolute) {
    return undefined;
  }

  const docsRelative = relativePosix(options.docsRoot, absolute);
  if (docsRelative) {
    const rewritten = decoded.endsWith(".md")
      ? (() => {
          const slug = docsRelative
            .replace(/\.md$/, "")
            .replace(/\/index$/, "");
          const suffix = slug === "index" ? "" : `${slug}/`;
          return `${options.basePath}/${options.locale}/guide/${suffix}${query}${hash}`;
        })()
      : `${options.basePath}${options.assetPrefix}${docsRelative}${query}${hash}`;
    return { absolute, docsRelative, rewritten };
  }

  const repoRelative = options.repoRoot
    ? relativePosix(options.repoRoot, absolute)
    : undefined;
  if (repoRelative) {
    return {
      absolute,
      repoRelative,
      rewritten: `${REPO_BLOB_URL}/${repoRelative}${query}${hash}`,
    };
  }
  return undefined;
}

export function rewriteDocHref(
  href: string,
  options: LinkRewriteOptions,
): string {
  const safe = sanitizeLinkUrl(href);
  if (!safe) {
    return "";
  }
  if (href.startsWith("#")) {
    return href;
  }
  if (href.startsWith("/api/")) {
    return `${options.basePath}/${options.locale}${href}`;
  }
  return resolveGuideLinkTarget(href, options)?.rewritten ?? href;
}

export function rewriteAssetSrc(
  src: string,
  options: LinkRewriteOptions,
): string {
  const { docsRoot, sourcePath, basePath, assetPrefix } = options;
  const safe = sanitizeAssetUrl(src);
  if (!safe) {
    return "";
  }
  if (!src || src.startsWith("/") || hasScheme(src)) {
    return src;
  }
  let decoded = src;
  try {
    decoded = decodeURIComponent(src);
  } catch {
    decoded = src;
  }
  const resolved = posix.normalize(
    posix.join(posix.dirname(sourcePath), decoded),
  );
  if (resolved.startsWith("..") || !existsSync(join(docsRoot, resolved))) {
    return src;
  }
  return `${basePath}${assetPrefix}${resolved}`;
}

function rewriteMarkdownText(markdown: string, options: LinkRewriteOptions) {
  return markdown
    .replace(/href="([^"]+)"/g, (match, href: string) => {
      const rewritten = rewriteDocHref(href, options);
      return rewritten === href ? match : `href="${rewritten}"`;
    })
    .replace(/\]\(([^)\s]+(?:\s+"[^"]*")?)\)/g, (match, target: string) => {
      const trimmed = target.trim();
      const rewritten = rewriteDocHref(trimmed, options);
      return rewritten === trimmed ? match : `](${rewritten})`;
    })
    .replace(
      /!\[([^\]]*)\]\(([^)\s]+)\)/g,
      (match, alt: string, src: string) => {
        const rewritten = rewriteAssetSrc(src, options);
        return rewritten === src ? match : `![${alt}](${rewritten})`;
      },
    )
    .replace(
      /<img\b([^>]*)\bsrc="([^"]+)"/g,
      (match, attrs: string, src: string) => {
        const rewritten = rewriteAssetSrc(src, options);
        return rewritten === src ? match : `<img${attrs}src="${rewritten}"`;
      },
    );
}

function rewriteMarkdownAst(markdown: string, options: LinkRewriteOptions) {
  const processor = remark().use(remarkGfm);
  processor.use(() => (tree: { type: string; children?: unknown[] }) => {
    const visit = (node: {
      type: string;
      url?: string;
      children?: unknown[];
    }) => {
      if (node.type === "link" && typeof node.url === "string") {
        node.url = rewriteDocHref(node.url, options);
      } else if (node.type === "image" && typeof node.url === "string") {
        node.url = rewriteAssetSrc(node.url, options);
      }
      for (const child of node.children ?? []) {
        visit(child as { type: string; url?: string; children?: unknown[] });
      }
    };
    visit(tree as { type: string; url?: string; children?: unknown[] });
  });
  return String(processor.processSync(markdown));
}

export function rewriteMarkdown(
  markdown: string,
  options: LinkRewriteOptions,
): string {
  return rewriteMarkdownAst(rewriteMarkdownText(markdown, options), options);
}

export function collectDocLinks(markdown: string): string[] {
  const links: string[] = [];
  const processor = remark().use(remarkGfm);
  processor.use(() => (tree: { type: string; children?: unknown[] }) => {
    const visit = (node: {
      type: string;
      url?: string;
      children?: unknown[];
    }) => {
      if (node.type === "link" && typeof node.url === "string") {
        links.push(node.url);
      }
      for (const child of node.children ?? []) {
        visit(child as { type: string; url?: string; children?: unknown[] });
      }
    };
    visit(tree as { type: string; url?: string; children?: unknown[] });
  });
  processor.runSync(processor.parse(markdown));
  for (const match of markdown.matchAll(/href="([^"]+)"/g)) {
    links.push(match[1] ?? "");
  }
  return links;
}
