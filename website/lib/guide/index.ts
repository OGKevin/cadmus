import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import {
  remarkHeading,
  structure,
  type StructuredData,
} from "fumadocs-core/mdx-plugins";
import type { TOCItemType } from "fumadocs-core/toc";
import { remark } from "remark";
import remarkGfm from "remark-gfm";
import { VFile } from "vfile";
import {
  collectDocLinks,
  includeSpecs,
  extractFirstH1,
  fallbackTitleForPath,
  prepareMarkdown,
  rewriteMarkdown,
  selectMarkdownSource,
  withEnglishHeadingIds,
  type LinkRewriteOptions,
  resolveGuideLinkTarget,
} from "./markdown.ts";
import {
  createBlocksParser,
  remarkCallouts,
  remarkFlattenHeadingLinks,
  remarkHtmlElements,
} from "./remark.ts";
import {
  collectNavigationEntries,
  loadNavigation,
  slugForPath,
  type NavigationEntry,
  type NavigationPage,
} from "./navigation.ts";
import type {
  GuideData,
  GuideDataOptions,
  GuideLocale,
  GuideNode,
  GuidePage,
  GuidePageNode,
  GuideSection,
  GuideSearchPage,
} from "./types.ts";

export type {
  GuideData,
  GuideDataOptions,
  GuideFolderNode,
  GuideLocale,
  GuideNode,
  GuidePage,
  GuidePageLink,
  GuidePageNode,
  GuidePageSection,
  GuideSection,
  GuideSectionKey,
  GuideSearchPage,
} from "./types.ts";

const ASSET_PREFIX = "/_shared/guide-assets/";

type PreparedPage = {
  entry: NavigationEntry;
  title: string;
  label: string;
  translated: boolean;
  markdown: string;
  body: string;
  sourceBody: string;
  toc: TOCItemType[];
  structuredData: StructuredData;
  headings: Set<string>;
  includedPaths: string[];
};
type LocaleData = {
  pages: GuidePage[];
  byPath: Map<string, GuidePage>;
  bySlug: Map<string, GuidePage>;
};

function findRepoRoot(start: string): string {
  for (const candidate of [
    start,
    resolve(start, ".."),
    resolve(start, "../.."),
  ]) {
    if (existsSync(join(candidate, "docs", "src", "navigation.json"))) {
      return candidate;
    }
  }
  throw new Error(`Could not find docs/src/navigation.json from ${start}`);
}

function slugKey(slug: readonly string[]): string {
  return slug.join("/");
}

function headingSet(toc: readonly TOCItemType[]): Set<string> {
  return new Set(toc.map((item) => item.url.replace(/^#/, "")));
}

function parsePageHeadings(body: string, sourcePath: string) {
  const parseBlocks = createBlocksParser();
  const file = new VFile({ value: body, path: sourcePath });
  const processor = remark()
    .use(remarkGfm)
    .use(remarkHtmlElements, parseBlocks)
    .use(remarkCallouts)
    .use(remarkFlattenHeadingLinks)
    .use(remarkHeading);
  processor.runSync(processor.parse(file), file);
  return {
    toc: (file.data.toc ?? []) as TOCItemType[],
    structuredData: structure(body, [remarkGfm]),
  };
}

function validatePageLinks(
  page: PreparedPage,
  knownPaths: ReadonlySet<string>,
  headingsByPath: ReadonlyMap<string, ReadonlySet<string>>,
  options: LinkRewriteOptions,
  locale: GuideLocale,
): void {
  for (const href of collectDocLinks(page.sourceBody)) {
    if (!href || href === "#") {
      continue;
    }
    if (/^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(href) || href.startsWith("/")) {
      continue;
    }
    const hashIndex = href.indexOf("#");
    const target = hashIndex === -1 ? href : href.slice(0, hashIndex);
    const hash = hashIndex === -1 ? "" : href.slice(hashIndex);
    if (!target) {
      const heading = hash.slice(1);
      if (
        heading &&
        !headingsByPath.get(page.entry.page)?.has(decodeURIComponent(heading))
      ) {
        throw new Error(
          `Broken heading link in ${locale} ${page.entry.page}: ${href}`,
        );
      }
      continue;
    }

    const resolved = resolveGuideLinkTarget(href, {
      ...options,
      sourcePath: page.entry.page,
      includedPaths: page.includedPaths,
      locale,
    });
    if (!resolved) {
      throw new Error(
        `Broken guide link in ${locale} ${page.entry.page}: ${href}`,
      );
    }
    if (!resolved.docsRelative) {
      continue;
    }
    if (target.endsWith(".md") && !knownPaths.has(resolved.docsRelative)) {
      throw new Error(
        `Internal link in ${locale} ${page.entry.page} points to a page that is not in docs/src/navigation.json: ${href}`,
      );
    }
    if (hash) {
      const heading = decodeURIComponent(hash.slice(1));
      if (!headingsByPath.get(resolved.docsRelative)?.has(heading)) {
        throw new Error(
          `Broken heading link in ${locale} ${page.entry.page}: ${href}`,
        );
      }
    }
  }
}

export function createGuideData(options: GuideDataOptions = {}): GuideData {
  const repoRoot = options.repoRoot ?? findRepoRoot(process.cwd());
  const docsRoot = join(repoRoot, "docs", "src");
  const i18nRoot = join(repoRoot, "docs", "i18n");
  const messagesRoot =
    options.messagesRoot ?? join(repoRoot, "website", "messages");
  const basePath = options.basePath ?? process.env.NEXT_PUBLIC_BASE_PATH ?? "";

  const navigation = loadNavigation(join(docsRoot, "navigation.json"));
  const entries = collectNavigationEntries(navigation);
  const knownPaths = new Set(entries.map((entry) => entry.page));
  const cache = new Map<string, LocaleData>();
  const messagesCache = new Map<string, unknown>();

  function readMessages(locale: GuideLocale): {
    changelog?: { title?: string };
    guide?: {
      pageLabels?: Record<string, unknown>;
    };
  } {
    if (messagesCache.has(locale)) {
      return messagesCache.get(locale) as {
        changelog?: { title?: string };
        guide?: { pageLabels?: Record<string, unknown> };
      };
    }
    let messages: {
      changelog?: { title?: string };
      guide?: { pageLabels?: Record<string, unknown> };
    } = {};
    try {
      messages = JSON.parse(
        readFileSync(join(messagesRoot, `${locale}.json`), "utf8"),
      ) as typeof messages;
    } catch {
      messages = {};
    }
    messagesCache.set(locale, messages);
    return messages;
  }

  const englishMessages = readMessages("en");
  for (const entry of entries) {
    if (entry.label === undefined) {
      continue;
    }
    const value = englishMessages.guide?.pageLabels?.[entry.label];
    if (typeof value !== "string" || value.length === 0) {
      throw new Error(
        `Missing guide.pageLabels.${entry.label} in website/messages/en.json`,
      );
    }
  }

  function pageLabel(locale: GuideLocale, key: string): string {
    const local = readMessages(locale).guide?.pageLabels?.[key];
    const english = englishMessages.guide?.pageLabels?.[key];
    if (typeof local === "string" && local.length > 0) {
      return local;
    }
    if (typeof english === "string" && english.length > 0) {
      return english;
    }
    throw new Error(
      `Missing guide.pageLabels.${key} in website/messages/en.json`,
    );
  }

  function prepareLocale(locale: GuideLocale): LocaleData {
    const cached = cache.get(locale);
    if (cached) {
      return cached;
    }

    const linkOptions: LinkRewriteOptions = {
      docsRoot,
      repoRoot,
      sourcePath: "",
      locale,
      basePath,
      assetPrefix: ASSET_PREFIX,
    };
    function makeEnglishPage(entry: NavigationEntry): PreparedPage {
      const englishPath = join(docsRoot, entry.page);
      const raw = prepareMarkdown(
        readFileSync(englishPath, "utf8"),
        englishPath,
        entry.page,
      );
      const { title, body } = extractFirstH1(
        raw,
        fallbackTitleForPath(entry.page),
      );
      const { toc, structuredData } = parsePageHeadings(body, entry.page);
      const includedPaths = includeSpecs(raw).map((spec) =>
        resolve(dirname(englishPath), spec.path),
      );
      const pageOptions = {
        ...linkOptions,
        sourcePath: entry.page,
        includedPaths,
      };
      return {
        entry,
        title,
        label: entry.label ?? title,
        translated: false,
        markdown: rewriteMarkdown(raw, pageOptions),
        body: rewriteMarkdown(body, pageOptions),
        sourceBody: body,
        toc,
        structuredData,
        headings: headingSet(toc),
        includedPaths,
      };
    }
    const prepared = entries.map((entry): PreparedPage => {
      const englishPath = join(docsRoot, entry.page);
      const selected = selectMarkdownSource({
        sourcePath: entry.page,
        locale,
        englishPath,
        i18nRoot,
      });
      if (selected.warning) {
        console.warn(selected.warning);
      }
      const includedPaths = includeSpecs(selected.text).map((spec) =>
        resolve(dirname(englishPath), spec.path),
      );
      const englishRaw = prepareMarkdown(
        readFileSync(englishPath, "utf8"),
        englishPath,
        entry.page,
      );
      const englishBody = extractFirstH1(
        englishRaw,
        fallbackTitleForPath(entry.page),
      ).body;
      const englishToc = parsePageHeadings(englishBody, entry.page).toc;
      const englishIds = englishToc.map((item) => item.url.replace(/^#/, ""));
      const englishLevels = englishToc.map((item) => item.depth);
      let markdown = prepareMarkdown(selected.text, englishPath, entry.page);
      let translated = selected.translated;
      if (locale !== "en" && selected.translated) {
        const aligned = withEnglishHeadingIds(
          markdown,
          englishIds,
          englishLevels,
        );
        if (aligned === undefined) {
          translated = false;
          console.warn(
            `Translated page ${entry.page} (${locale}) has different headings; showing English.`,
          );
          markdown = englishRaw;
        } else {
          markdown = aligned;
        }
      }
      const { title, body } = extractFirstH1(
        markdown,
        fallbackTitleForPath(entry.page),
      );
      const { toc, structuredData } = parsePageHeadings(body, entry.page);
      const pageOptions = {
        ...linkOptions,
        sourcePath: entry.page,
        includedPaths,
      };
      return {
        entry,
        title,
        label:
          entry.page === "CHANGELOG.md"
            ? changelogLabel(locale)
            : entry.label !== undefined
              ? pageLabel(locale, entry.label)
              : title,
        translated,
        markdown: rewriteMarkdown(markdown, pageOptions),
        body: rewriteMarkdown(body, pageOptions),
        sourceBody: body,
        toc,
        structuredData,
        headings: headingSet(toc),
        includedPaths,
      };
    });

    const headingsByPath = new Map(
      prepared.map((page) => [page.entry.page, page.headings]),
    );
    for (let index = 0; index < prepared.length; index += 1) {
      const page = prepared[index];
      if (!page) {
        continue;
      }
      try {
        validatePageLinks(
          page,
          knownPaths,
          headingsByPath,
          linkOptions,
          locale,
        );
      } catch (error) {
        if (locale === "en" || !page.translated) {
          throw error;
        }
        console.warn(
          `Broken guide link in translated page ${page.entry.page} (${locale}); showing English: ${
            error instanceof Error ? error.message : String(error)
          }`,
        );
        const fallback = makeEnglishPage(page.entry);
        prepared[index] = fallback;
        headingsByPath.set(page.entry.page, fallback.headings);
      }
    }

    const pages: GuidePage[] = prepared.map((page, index) => {
      const slug = slugForPath(page.entry.page);
      const url = `${basePath}/${locale}/guide/${slug.length > 0 ? `${slug.join("/")}/` : ""}`;
      const previous = prepared[index - 1];
      const next = prepared[index + 1];
      return {
        locale,
        sourcePath: page.entry.page,
        slug,
        url,
        title: page.title,
        label: page.label,
        section: page.entry.section,
        translated: page.translated,
        body: page.sourceBody,
        markdown: page.markdown,
        toc: page.toc,
        structuredData: page.structuredData,
        previous: previous
          ? {
              title: previous.label,
              url: previousPageUrl(previous.entry.page, locale, basePath),
            }
          : undefined,
        next: next
          ? {
              title: next.label,
              url: previousPageUrl(next.entry.page, locale, basePath),
            }
          : undefined,
      };
    });
    const byPath = new Map(pages.map((page) => [page.sourcePath, page]));
    const bySlug = new Map(pages.map((page) => [slugKey(page.slug), page]));
    const result = { pages, byPath, bySlug };
    cache.set(locale, result);
    return result;
  }

  function getLocales(): string[] {
    return readdirSync(messagesRoot)
      .filter((name) => name.endsWith(".json"))
      .map((name) => name.replace(/\.json$/, ""))
      .sort();
  }

  function changelogLabel(locale: GuideLocale): string {
    return readMessages(locale).changelog?.title || "Changelog";
  }
  function getSections(locale: GuideLocale): GuideSection[] {
    const { byPath } = prepareLocale(locale);
    const makePage = (node: NavigationPage): GuidePageNode | null => {
      const page = byPath.get(node.page);
      if (!page) {
        return null;
      }
      return {
        type: "page",
        label: page.label,
        sourcePath: page.sourcePath,
        slug: page.slug,
        url: page.url,
      };
    };
    const makeNode = (node: NavigationPage): GuideNode | null => {
      const index = makePage(node);
      if (node.children.length === 0) {
        return index;
      }
      const items = node.children
        .map(makeNode)
        .filter((item): item is GuideNode => item !== null);
      if (items.length === 0) {
        return index;
      }
      return {
        type: "folder",
        label: index?.label ?? node.label ?? node.page,
        items,
        index: index ?? undefined,
      };
    };

    const sections = navigation.sections.map(
      (section): GuideSection => ({
        id: section.id,
        items: section.pages
          .map(makeNode)
          .filter((node): node is GuideNode => node !== null),
      }),
    );
    const userGuide = sections.find((section) => section.id === "userGuide");
    if (userGuide) {
      const url = `${basePath}/${locale}/guide/changelog/`;
      const changelogNode: GuidePageNode = {
        type: "page",
        label: changelogLabel(locale),
        sourcePath: "CHANGELOG.md",
        slug: ["changelog"],
        url,
      };
      if (
        !userGuide.items.some(
          (item) => item.type === "page" && item.url === url,
        )
      ) {
        userGuide.items.push(changelogNode);
      }
    }
    return sections;
  }

  function getPages(locale: GuideLocale): GuidePage[] {
    return prepareLocale(locale).pages;
  }

  function getPage(
    locale: GuideLocale,
    slug: readonly string[],
  ): GuidePage | undefined {
    return prepareLocale(locale).bySlug.get(slugKey(slug));
  }

  function getPageByPath(
    locale: GuideLocale,
    sourcePath: string,
  ): GuidePage | undefined {
    return prepareLocale(locale).byPath.get(sourcePath);
  }

  function getSearchPages(locale?: GuideLocale): GuideSearchPage[] {
    const locales = locale === undefined ? getLocales() : [locale];
    return locales.flatMap((current) =>
      getPages(current).map((page) => ({
        locale: current,
        sourcePath: page.sourcePath,
        title: page.title,
        url: page.url,
        section: page.section,
        content: page.structuredData.contents
          .map((content) => content.content)
          .join("\n\n"),
        structuredData: page.structuredData,
      })),
    );
  }

  function getLinkOptions(
    locale: GuideLocale,
    sourcePath: string,
  ): LinkRewriteOptions {
    const englishPath = join(docsRoot, sourcePath);
    const includedPaths = existsSync(englishPath)
      ? includeSpecs(readFileSync(englishPath, "utf8")).map((spec) =>
          resolve(dirname(englishPath), spec.path),
        )
      : [];
    return {
      docsRoot,
      repoRoot,
      sourcePath,
      locale,
      basePath,
      assetPrefix: ASSET_PREFIX,
      includedPaths,
    };
  }
  function getMarkdown(locale: GuideLocale, sourcePath: string): string {
    const page = getPageByPath(locale, sourcePath);
    if (!page) {
      throw new Error(`Unknown guide page: ${sourcePath}`);
    }
    return page.markdown;
  }

  return {
    getLocales,
    getSections,
    getPages,
    getPage,
    getPageByPath,
    getLinkOptions,
    getSearchPages,
    getMarkdown,
  };
}

function previousPageUrl(
  sourcePath: string,
  locale: GuideLocale,
  basePath: string,
): string {
  const slug = slugForPath(sourcePath);
  return `${basePath}/${locale}/guide/${slug.length > 0 ? `${slug.join("/")}/` : ""}`;
}

export const guideData = createGuideData();

export const getGuideLocales = guideData.getLocales;
export const getGuideSections = guideData.getSections;
export const getGuidePages = guideData.getPages;
export const getGuidePage = guideData.getPage;
export const getGuideLinkOptions = guideData.getLinkOptions;
