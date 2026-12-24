export type ChangelogSectionKind =
  | "breaking"
  | "features"
  | "fixes"
  | "performance"
  | "refactoring"
  | "other";

export type ChangelogSection = {
  id: string;
  title: string;
  kind: ChangelogSectionKind;
  items: string[];
};

export type ChangelogRelease = {
  id: string;
  title: string;
  version: string;
  url?: string;
  date: Date;
  anchor: string;
  content: string;
  sections: ChangelogSection[];
};

export type ChangelogProseSection = {
  id: string;
  title: string;
  anchor: string;
  content: string;
};

export type ChangelogItem =
  | { type: "release"; release: ChangelogRelease }
  | { type: "section"; section: ChangelogProseSection };

export type ChangelogDocument = {
  releases: ChangelogRelease[];
  prose: ChangelogProseSection[];
  items: ChangelogItem[];
};

const SECTION_DEFINITIONS: Record<
  string,
  { id: string; title: string; kind: ChangelogSectionKind }
> = {
  "breaking changes": {
    id: "breaking",
    title: "Breaking changes",
    kind: "breaking",
  },
  features: { id: "features", title: "Features", kind: "features" },
  "bug fixes": { id: "bug-fixes", title: "Bug fixes", kind: "fixes" },
  "performance improvements": {
    id: "performance",
    title: "Performance improvements",
    kind: "performance",
  },
  "code refactoring": {
    id: "code-refactoring",
    title: "Code refactoring",
    kind: "refactoring",
  },
  reverts: { id: "reverts", title: "Reverts", kind: "other" },
  documentation: {
    id: "documentation",
    title: "Documentation",
    kind: "other",
  },
  styles: { id: "styles", title: "Styles", kind: "other" },
  "build system": {
    id: "build-system",
    title: "Build system",
    kind: "other",
  },
  "continuous integration": {
    id: "continuous-integration",
    title: "Continuous integration",
    kind: "other",
  },
  tests: { id: "tests", title: "Tests", kind: "other" },
  chores: { id: "chores", title: "Chores", kind: "other" },
  "miscellaneous chores": {
    id: "miscellaneous-chores",
    title: "Miscellaneous chores",
    kind: "other",
  },
  dependencies: {
    id: "dependencies",
    title: "Dependencies",
    kind: "other",
  },
};

const RELEASE_HEADING =
  /^##\s+(?:\[([^\]]+)\]\(([^)]+)\)|(.+?))\s+\((\d{4}-\d{2}-\d{2})\)\s*$/;
const SECTION_HEADING = /^###\s+(.+?)\s*$/;
const BULLET_RE = /^[-*] /;
const VERSION_PATTERN = /\d+\.\d+(?:\.\d+)?(?:[-+][0-9A-Za-z.-]+)?/;
const VERSION_HEADING = /^v?\d+\.\d+(?:\.\d+)?(?:[-+][0-9A-Za-z.-]+)?(?:\s|$)/i;
const LINKED_VERSION_HEADING = /^\[[^\]]*\d+\.\d+/;
const COMPARE_LINK = /\/compare\//;

interface DraftRelease {
  title: string;
  version: string;
  url?: string;
  date: Date;
  lines: string[];
  sections: ChangelogSection[];
}

function slugify(text: string): string {
  const slug = text
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return slug || "section";
}

function parseDate(isoDate: string): Date | null {
  const date = new Date(`${isoDate}T00:00:00.000Z`);
  if (Number.isNaN(date.getTime())) return null;
  if (date.toISOString().slice(0, 10) !== isoDate) return null;
  return date;
}

function isReleaseLikeHeading(text: string): boolean {
  return (
    VERSION_HEADING.test(text) ||
    LINKED_VERSION_HEADING.test(text) ||
    (text.startsWith("[") && COMPARE_LINK.test(text))
  );
}

function createSection(draft: DraftRelease, heading: string): ChangelogSection {
  const cleaned =
    heading.replace(/^⚠\uFE0F?\s*/u, "").trim() || "Other changes";
  const definition = SECTION_DEFINITIONS[cleaned.toLowerCase()];
  const baseId = definition?.id ?? slugify(cleaned);
  let id = baseId;
  let suffix = 2;
  while (draft.sections.some((section) => section.id === id)) {
    id = `${baseId}-${suffix}`;
    suffix += 1;
  }
  return {
    id,
    title: definition?.title ?? cleaned,
    kind: definition?.kind ?? "other",
    items: [],
  };
}

export function releaseAnchor(id: string): string {
  return `release-${id.replace(/[^a-zA-Z0-9._-]+/g, "-")}`;
}

export function parseChangelog(markdown: string): ChangelogDocument {
  const releases: ChangelogRelease[] = [];
  const prose: ChangelogProseSection[] = [];
  const items: ChangelogItem[] = [];
  const usedSectionIds = new Set<string>();

  let current: DraftRelease | null = null;
  let currentSection: ChangelogSection | null = null;
  let currentBullet: { section: ChangelogSection; index: number } | null = null;
  let currentProse: { title: string; lines: string[] } | null = null;

  function flushRelease(): void {
    if (!current) return;
    const version = current.version;
    const id = /^v/i.test(current.title) ? current.title : `v${version}`;
    const release: ChangelogRelease = {
      id,
      title: current.title,
      version,
      url: current.url,
      date: current.date,
      anchor: releaseAnchor(id),
      content: current.lines.join("\n").trim(),
      sections: current.sections,
    };
    releases.push(release);
    items.push({ type: "release", release });
    current = null;
    currentSection = null;
    currentBullet = null;
  }

  function flushProse(): void {
    if (!currentProse) return;
    const title = currentProse.title;
    const baseId = slugify(title);
    let id = baseId;
    let suffix = 2;
    while (usedSectionIds.has(id)) {
      id = `${baseId}-${suffix}`;
      suffix += 1;
    }
    usedSectionIds.add(id);
    const section: ChangelogProseSection = {
      id,
      title,
      anchor: id,
      content: currentProse.lines.join("\n").trim(),
    };
    prose.push(section);
    items.push({ type: "section", section });
    currentProse = null;
  }

  const lines = markdown.split(/\r?\n/);
  for (let lineIndex = 0; lineIndex < lines.length; lineIndex += 1) {
    const line = lines[lineIndex] ?? "";

    if (/^##\s+/.test(line)) {
      const headingText = line.replace(/^##\s+/, "").trim();
      const release = RELEASE_HEADING.exec(line);

      if (release) {
        flushRelease();
        flushProse();
        const title = (release[1] ?? release[3] ?? "").trim();
        const isoDate = release[4] ?? "";
        const version = VERSION_PATTERN.exec(title)?.[0];
        if (!title || !version) {
          throw new Error(
            `Cannot parse changelog release heading on line ${lineIndex + 1}: ${line}`,
          );
        }
        const date = parseDate(isoDate);
        if (!date) {
          throw new Error(
            `Invalid changelog release date on line ${lineIndex + 1}: ${line}`,
          );
        }
        current = {
          title,
          version,
          url: release[2],
          date,
          lines: [],
          sections: [],
        };
        continue;
      }

      if (isReleaseLikeHeading(headingText)) {
        throw new Error(
          `Cannot parse changelog release heading on line ${lineIndex + 1}: ${line}`,
        );
      }

      flushRelease();
      flushProse();
      currentProse = { title: headingText, lines: [] };
      continue;
    }

    if (currentProse) {
      currentProse.lines.push(line);
      continue;
    }
    if (!current) continue;

    current.lines.push(line);
    if (line.trim() === "") {
      currentBullet = null;
      continue;
    }

    const sectionHeading = SECTION_HEADING.exec(line);
    if (sectionHeading) {
      currentSection = createSection(current, sectionHeading[1] ?? "");
      current.sections.push(currentSection);
      currentBullet = null;
      continue;
    }

    if (BULLET_RE.test(line)) {
      if (!currentSection) {
        currentSection = createSection(current, "Other changes");
        current.sections.push(currentSection);
      }
      currentSection.items.push(line.slice(2));
      currentBullet = {
        section: currentSection,
        index: currentSection.items.length - 1,
      };
      continue;
    }

    const trimmed = line.trim();
    if (currentBullet) {
      currentBullet.section.items[currentBullet.index] += `\n${trimmed}`;
      continue;
    }

    if (!currentSection) {
      currentSection = createSection(current, "Other changes");
      current.sections.push(currentSection);
    }
    currentSection.items.push(trimmed);
  }

  flushRelease();
  flushProse();

  return { releases, prose, items };
}
