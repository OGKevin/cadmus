import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { GuidePageSection, GuideSectionKey } from "../guide/types.ts";

type Messages = {
  guide?: { sections?: Partial<Record<GuideSectionKey, string>> };
  guideSearch?: { overview?: string };
  changelog?: { title?: string };
};

export type SearchLabels = {
  changelogTitle: string;
  section: (section: GuidePageSection) => string;
};

export function loadSearchLabels(
  locale: string,
  messagesRoot: string,
): SearchLabels {
  function read(name: string): Messages {
    return JSON.parse(
      readFileSync(join(messagesRoot, `${name}.json`), "utf8"),
    ) as Messages;
  }

  const english = read("en");
  const local = locale === "en" ? english : read(locale);
  const sections = {
    ...english.guide?.sections,
    ...local.guide?.sections,
  } as Record<GuideSectionKey, string>;

  return {
    changelogTitle:
      local.changelog?.title || english.changelog?.title || "Changelog",
    section(section: GuidePageSection): string {
      if (section === "overview") {
        return (
          local.guideSearch?.overview ||
          english.guideSearch?.overview ||
          "Overview"
        );
      }
      return sections[section];
    },
  };
}
