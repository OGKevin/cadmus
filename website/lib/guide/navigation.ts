import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";

export const GUIDE_SECTION_IDS = [
  "userGuide",
  "contributorGuide",
  "architectureDecisions",
  "investigations",
] as const;

export type GuideSectionKey = (typeof GUIDE_SECTION_IDS)[number];

export type GuidePageSection = GuideSectionKey | "overview";

export type NavigationPage = {
  page: string;
  label?: string;
  children: NavigationPage[];
};

export type NavigationSection = {
  id: GuideSectionKey;
  pages: NavigationPage[];
};

export type Navigation = {
  overview: NavigationPage;
  sections: NavigationSection[];
};

export type NavigationEntry = {
  page: string;
  label?: string;
  section: GuidePageSection;
};

function isSectionKey(value: unknown): value is GuideSectionKey {
  return (
    typeof value === "string" &&
    (GUIDE_SECTION_IDS as readonly string[]).includes(value)
  );
}

function parseObject(
  value: unknown,
  file: string,
  description: string,
): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${file}: ${description} must be an object`);
  }
  return value as Record<string, unknown>;
}

export function loadNavigation(navigationPath: string): Navigation {
  const file = navigationPath;
  let parsed: unknown;
  try {
    parsed = JSON.parse(readFileSync(file, "utf8"));
  } catch (error) {
    throw new Error(
      `${file}: invalid JSON: ${error instanceof Error ? error.message : String(error)}`,
    );
  }
  const root = parseObject(parsed, file, "navigation");
  for (const key of Object.keys(root)) {
    if (key !== "overview" && key !== "sections") {
      throw new Error(`${file}: unknown property "${key}"`);
    }
  }
  if (!("overview" in root)) {
    throw new Error(`${file}: missing overview`);
  }
  if (!Array.isArray(root.sections)) {
    throw new Error(`${file}: expected a sections array`);
  }

  const docsRoot = dirname(file);
  const seenPages = new Set<string>();

  function normalizePage(
    input: unknown,
    section: GuidePageSection,
  ): NavigationPage {
    let entry: Record<string, unknown>;
    if (typeof input === "string") {
      entry = { page: input };
    } else {
      entry = parseObject(
        input,
        file,
        `page entry ${JSON.stringify(input)} in ${section}`,
      );
      for (const key of Object.keys(entry)) {
        if (key !== "page" && key !== "label" && key !== "children") {
          throw new Error(
            `${file}: unknown property "${key}" on page entry ${
              typeof entry.page === "string"
                ? `"${entry.page}"`
                : JSON.stringify(input)
            }`,
          );
        }
      }
    }

    const page = entry.page;
    if (typeof page !== "string" || page.length === 0) {
      throw new Error(
        `${file}: invalid page entry ${JSON.stringify(input)} in ${section}`,
      );
    }
    if (seenPages.has(page)) {
      throw new Error(`${file}: page listed twice: "${page}"`);
    }
    seenPages.add(page);
    if (!existsSync(join(docsRoot, page))) {
      throw new Error(`${file}: page file does not exist: "${page}"`);
    }

    const label = entry.label;
    if (
      label !== undefined &&
      (typeof label !== "string" || label.length === 0)
    ) {
      throw new Error(`${file}: invalid label for "${page}"`);
    }
    const rawChildren = entry.children ?? [];
    if (!Array.isArray(rawChildren)) {
      throw new Error(`${file}: children for "${page}" must be an array`);
    }
    return {
      page,
      ...(label === undefined ? {} : { label }),
      children: rawChildren.map((child) => normalizePage(child, section)),
    };
  }

  const overview = normalizePage(root.overview, "overview");
  const sections: NavigationSection[] = [];
  const seenSections = new Set<GuideSectionKey>();

  for (const rawSection of root.sections) {
    const section = parseObject(
      rawSection,
      file,
      `section ${JSON.stringify(rawSection)}`,
    );
    for (const key of Object.keys(section)) {
      if (key !== "id" && key !== "pages") {
        throw new Error(
          `${file}: unknown property "${key}" on section ${
            typeof section.id === "string"
              ? `"${section.id}"`
              : JSON.stringify(section.id)
          }`,
        );
      }
    }
    const id = section.id;
    if (!isSectionKey(id)) {
      throw new Error(`${file}: unknown section id ${JSON.stringify(id)}`);
    }
    if (seenSections.has(id)) {
      throw new Error(`${file}: repeated section id "${id}"`);
    }
    seenSections.add(id);
    if (!Array.isArray(section.pages)) {
      throw new Error(`${file}: section "${id}" pages must be an array`);
    }
    sections.push({
      id,
      pages: section.pages.map((page) => normalizePage(page, id)),
    });
  }

  return { overview, sections };
}

export function collectNavigationEntries(
  navigation: Navigation,
): NavigationEntry[] {
  const entries: NavigationEntry[] = [];

  function visit(node: NavigationPage, section: GuidePageSection): void {
    entries.push({ page: node.page, label: node.label, section });
    for (const child of node.children) {
      visit(child, section);
    }
  }

  visit(navigation.overview, "overview");
  for (const section of navigation.sections) {
    for (const page of section.pages) {
      visit(page, section.id);
    }
  }
  return entries;
}

export function slugForPath(sourcePath: string): string[] {
  const withoutExtension = sourcePath.replace(/\.md$/, "");
  if (withoutExtension === "index" || withoutExtension.endsWith("/index")) {
    const parent = withoutExtension.slice(0, -"/index".length);
    return parent ? parent.split("/") : [];
  }
  return withoutExtension.split("/");
}
