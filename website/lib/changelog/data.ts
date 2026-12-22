import type {
  ChangelogDocument,
  ChangelogProseSection,
  ChangelogRelease,
} from "./parse.ts";
import { releaseAnchor } from "./parse.ts";

export function changelogEntryAnchor(
  release: Pick<ChangelogRelease, "id">,
): string {
  return releaseAnchor(release.id);
}

export function plainInlineMarkdown(markdown: string): string {
  return markdown
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

export const RELEASES_URL = "https://github.com/OGKevin/cadmus/releases";

export type ClientRelease = Omit<ChangelogRelease, "date"> & { date: string };

export type ClientChangelogDocument = {
  releases: ClientRelease[];
  items: (
    | { type: "release"; release: ClientRelease }
    | { type: "section"; section: ChangelogProseSection }
  )[];
};

function clientRelease(release: ChangelogRelease): ClientRelease {
  return { ...release, date: release.date.toISOString() };
}

export function changelogForClient(
  document: ChangelogDocument,
): ClientChangelogDocument {
  return {
    releases: document.releases.map(clientRelease),
    items: document.items.map((item) =>
      item.type === "release"
        ? { type: "release", release: clientRelease(item.release) }
        : { type: "section", section: item.section },
    ),
  };
}
