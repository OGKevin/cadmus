import { join } from "node:path";
import type { ChangelogDocument } from "../changelog/parse.ts";
import { plainInlineMarkdown } from "../changelog/data.ts";
import { guideHref } from "../doc-hrefs.ts";
import type { GuideData, GuideSearchPage } from "../guide/types.ts";
import { extractMarkdownText } from "./extract.ts";
import { loadSearchLabels } from "./labels.ts";
import type {
  DocsSearchIndex,
  SearchPageRecord,
  SearchSectionRecord,
} from "./types.ts";

type GuideSource = Pick<
  GuideData,
  "getLocales" | "getSearchPages" | "getPages"
>;

export type BuildSearchIndexOptions = { messagesRoot?: string };

function pageSections(page: GuideSearchPage): SearchSectionRecord[] {
  const headingTitles = new Map(
    page.structuredData.headings.map((heading) => [
      heading.id,
      extractMarkdownText(heading.content),
    ]),
  );
  const byHeading = new Map<string, string[]>();
  const leading: string[] = [];

  for (const content of page.structuredData.contents) {
    const text = extractMarkdownText(content.content);
    if (!text) continue;
    if (content.heading) {
      const bucket = byHeading.get(content.heading) ?? [];
      bucket.push(text);
      byHeading.set(content.heading, bucket);
    } else {
      leading.push(text);
    }
  }

  const sections: SearchSectionRecord[] = [];
  if (leading.length > 0) {
    sections.push({
      title: extractMarkdownText(page.title),
      content: leading.join(" "),
    });
  }
  for (const [anchor, title] of headingTitles) {
    const content = (byHeading.get(anchor) ?? []).join(" ");
    if (title || content) {
      sections.push({ title, anchor, content });
    }
  }
  for (const [anchor, contents] of byHeading) {
    if (!headingTitles.has(anchor)) {
      sections.push({ title: anchor, anchor, content: contents.join(" ") });
    }
  }
  return sections;
}

function changelogSections(document: ChangelogDocument): SearchSectionRecord[] {
  return document.items.map((item) => {
    if (item.type === "section") {
      return {
        title: item.section.title,
        anchor: item.section.anchor,
        content: plainInlineMarkdown(item.section.content),
      };
    }
    const release = item.release;
    const date = release.date.toISOString().slice(0, 10);
    const content = [
      `Released ${date}`,
      ...release.sections.map(
        (section) =>
          `${section.title}: ${section.items.map(plainInlineMarkdown).join("; ")}`,
      ),
    ].join(" ");
    return {
      title: `${release.title} (${date})`,
      anchor: release.anchor,
      content,
    };
  });
}

export function buildSearchIndex(
  guide: GuideSource,
  changelog: ChangelogDocument,
  options: BuildSearchIndexOptions = {},
): DocsSearchIndex {
  const messagesRoot = options.messagesRoot ?? join(process.cwd(), "messages");
  const pages: SearchPageRecord[] = [];
  const seen = new Set<string>();

  function add(page: SearchPageRecord): void {
    if (seen.has(page.id)) {
      throw new Error(`Duplicate search page: ${page.id}`);
    }
    seen.add(page.id);
    pages.push(page);
  }

  for (const locale of guide.getLocales()) {
    const labels = loadSearchLabels(locale, messagesRoot);
    for (const page of guide.getSearchPages(locale)) {
      const sections = pageSections(page);
      add({
        id: `${locale}:${page.url}`,
        locale,
        section: labels.section(page.section),
        title: extractMarkdownText(page.title),
        url: page.url,
        content: sections
          .map((section) => `${section.title} ${section.content}`)
          .join(" "),
        sections,
      });
    }
    const url = `${guideHref(locale)}changelog/`;
    const sections = changelogSections(changelog);
    add({
      id: `${locale}:${url}`,
      locale,
      section: labels.section("userGuide"),
      title: labels.changelogTitle,
      url,
      content: sections
        .map((section) => `${section.title} ${section.content}`)
        .join(" "),
      sections,
    });
  }

  return { version: 1, pages };
}
