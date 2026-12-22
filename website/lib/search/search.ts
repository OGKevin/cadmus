import { cleanSearchText, searchableText } from "./text.ts";
import type { DocsSearchIndex, SearchPageRecord } from "./types.ts";

export type SearchHit = {
  id: string;
  title: string;
  url: string;
  content: string;
};

export type SearchGroup = {
  page: SearchPageRecord;
  hits: SearchHit[];
};

type Match = { exact: number; full: boolean; score: number };
type RankedHit = SearchHit & { page: boolean; rank: number; tier: number };

function stem(word: string): string {
  if (word.length > 4) {
    return word.replace(/(?:azioni|azione|mente|s|i|e)$/, "") || word;
  }
  return word;
}

function words(value: string): string[] {
  return searchableText(value)
    .split(/[^a-z0-9]+/)
    .filter((word) => word.length > 0)
    .map(stem);
}

function match(value: string, tokens: readonly string[]): Match | null {
  const haystack = words(value);
  let exact = 0;
  let score = 0;
  for (const token of tokens) {
    let matches = 0;
    for (const word of haystack) {
      if (word === token) {
        exact += 1;
        matches += 1;
      } else if (word.length >= 3 && word.startsWith(token)) {
        matches += 1;
      }
    }
    if (matches === 0) return null;
    score += matches;
  }
  return {
    exact,
    full:
      haystack.length === tokens.length &&
      tokens.every((token, index) => haystack[index] === token),
    score,
  };
}

function rankOf(found: Match, heading: boolean): number {
  const full = heading ? 100_000 : 1_000_000;
  const exact = heading ? 1_000 : 10_000;
  return (found.full ? full : 0) + found.exact * exact + found.score;
}

function excerpt(content: string, tokens: readonly string[]): string {
  const clean = cleanSearchText(content);
  const lower = searchableText(clean);
  const positions = tokens
    .map((token) => lower.indexOf(token))
    .filter((index) => index >= 0)
    .sort((a, b) => a - b);
  const first = positions[0];

  if (first === undefined) {
    return clean.slice(0, 180);
  }

  let start = Math.max(0, first - 48);
  let end = Math.min(clean.length, first + 160);
  if (start > 0) {
    const boundary = clean.lastIndexOf(" ", start);
    start = boundary === -1 ? 0 : boundary + 1;
  }
  if (end < clean.length) {
    const boundary = clean.indexOf(" ", end);
    end = boundary === -1 ? clean.length : boundary;
  }

  return `${start > 0 ? "…" : ""}${clean.slice(start, end)}${
    end < clean.length ? "…" : ""
  }`;
}

export function searchDocs(
  index: DocsSearchIndex,
  locale: string,
  query: string,
): SearchGroup[] {
  const tokens = words(query);
  if (tokens.length === 0) return [];

  const groups: {
    page: SearchPageRecord;
    hits: RankedHit[];
    rank: number;
    tier: number;
  }[] = [];

  for (const page of index.pages) {
    if (page.locale !== locale) continue;
    const titleMatch = match(page.title, tokens);
    const allBody = page.sections
      .map((section) => `${section.title} ${section.content}`)
      .join(" ");
    const bodyMatch = titleMatch === null ? match(allBody, tokens) : null;
    if (titleMatch === null && bodyMatch === null) continue;

    const hits: RankedHit[] = [
      {
        id: `${page.id}:page`,
        page: true,
        title: cleanSearchText(page.title),
        url: page.url,
        content: cleanSearchText(page.section),
        rank:
          titleMatch === null
            ? rankOf(bodyMatch!, false)
            : rankOf(titleMatch, false),
        tier: -1,
      },
    ];
    let tier = titleMatch === null ? 2 : 0;

    for (const section of page.sections) {
      const headingMatch = match(section.title, tokens);
      const contentMatch = match(section.content, tokens);
      if (headingMatch === null && contentMatch === null) continue;

      const sectionTier = headingMatch === null ? 2 : 1;
      tier = Math.min(tier, sectionTier);
      hits.push({
        id: `${page.id}:${section.anchor ?? section.title}`,
        page: false,
        title: cleanSearchText(section.title),
        url: section.anchor ? `${page.url}#${section.anchor}` : page.url,
        content:
          excerpt(section.content, tokens) || cleanSearchText(section.title),
        rank:
          headingMatch === null
            ? rankOf(contentMatch!, false)
            : rankOf(headingMatch, true),
        tier: sectionTier,
      });
    }

    hits.sort(
      (a, b) =>
        Number(b.page) - Number(a.page) || a.tier - b.tier || b.rank - a.rank,
    );
    groups.push({
      page,
      hits,
      rank: Math.max(...hits.map((hit) => hit.rank)),
      tier,
    });
  }

  groups.sort((a, b) => {
    return (
      a.tier - b.tier ||
      Number(a.page.url.endsWith("/changelog/")) -
        Number(b.page.url.endsWith("/changelog/")) ||
      b.rank - a.rank ||
      a.page.title.localeCompare(b.page.title)
    );
  });

  return groups.map(({ page, hits }) => ({
    page,
    hits: hits.map(({ page: _page, rank: _rank, tier: _tier, ...hit }) => hit),
  }));
}
