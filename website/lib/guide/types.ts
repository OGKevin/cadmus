import type { StructuredData } from "fumadocs-core/mdx-plugins";
import type { TOCItemType } from "fumadocs-core/toc";
import type { LinkRewriteOptions } from "./markdown.ts";
import type { GuidePageSection, GuideSectionKey } from "./navigation.ts";

export type { GuidePageSection, GuideSectionKey } from "./navigation.ts";

export type GuideLocale = string;

export type GuidePageLink = {
  title: string;
  url: string;
};

export type GuidePageNode = {
  type: "page";
  label: string;
  sourcePath: string;
  slug: string[];
  url: string;
};

export type GuideFolderNode = {
  type: "folder";
  label: string;
  items: GuideNode[];
  index?: GuidePageNode;
};

export type GuideNode = GuidePageNode | GuideFolderNode;

export type GuideSection = {
  id: GuideSectionKey;
  items: GuideNode[];
};

export type GuidePage = {
  locale: GuideLocale;
  sourcePath: string;
  slug: string[];
  url: string;
  title: string;
  label: string;
  section: GuidePageSection;
  translated: boolean;
  body: string;
  markdown: string;
  toc: TOCItemType[];
  structuredData: StructuredData;
  previous?: GuidePageLink;
  next?: GuidePageLink;
};

export type GuideSearchPage = {
  locale: GuideLocale;
  sourcePath: string;
  title: string;
  url: string;
  section: GuidePageSection;
  content: string;
  structuredData: StructuredData;
};

export type GuideDataOptions = {
  repoRoot?: string;
  messagesRoot?: string;
  basePath?: string;
};

export type GuideData = {
  getLocales(): string[];
  getSections(locale: GuideLocale): GuideSection[];
  getPages(locale: GuideLocale): GuidePage[];
  getPage(locale: GuideLocale, slug: readonly string[]): GuidePage | undefined;
  getPageByPath(locale: GuideLocale, sourcePath: string): GuidePage | undefined;
  getSearchPages(locale?: GuideLocale): GuideSearchPage[];
  getLinkOptions(locale: GuideLocale, sourcePath: string): LinkRewriteOptions;
  getMarkdown(locale: GuideLocale, sourcePath: string): string;
};
