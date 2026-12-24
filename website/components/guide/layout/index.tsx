import { getTranslations } from "next-intl/server";
import { getGuidePages, getGuideSections } from "@/lib/guide";
import type { GuidePageNode, GuideSectionKey } from "@/lib/guide/types";
import { flattenGuideNodes, isFlatSection } from "./sections";
import { GuideShell } from "./shell";
import type { GuideSectionView } from "./types";

export { GuideShell } from "./shell";
export { GuideScrollbar } from "./scrollbar";
export { GuideBreadcrumbs } from "./breadcrumbs";
export { DocsFrame } from "./frame";
export {
  ThemeControl,
  ThemeDesktopControl,
  ThemePhoneMenu,
} from "./theme-control";
export {
  flattenGuideNodes,
  findGuideNodePath,
  isFlatSection,
} from "./sections";
export type { GuideSectionKey } from "@/lib/guide/types";
export type { GuideSectionView } from "./types";

export async function GuideFrame({
  locale,
  children,
}: {
  locale: string;
  children: React.ReactNode;
}) {
  const t = await getTranslations({ locale, namespace: "guide" });
  const labels = t.raw("sections") as Record<GuideSectionKey, string>;
  const sections = getGuideSections(locale);
  const pages = getGuidePages(locale);
  const overview = pages.find((page) => page.slug.length === 0);
  const overviewNode: GuidePageNode | undefined = overview
    ? {
        type: "page",
        label: overview.label,
        sourcePath: overview.sourcePath,
        slug: overview.slug,
        url: overview.url,
      }
    : undefined;
  const views: GuideSectionView[] = sections.map((section) => {
    const id = section.id;
    const items = isFlatSection(id)
      ? (flattenGuideNodes(section.items) as GuideSectionView["items"])
      : section.items;
    return {
      id,
      label: labels[id],
      items,
    };
  });

  return (
    <GuideShell sections={views} overview={overviewNode}>
      {children}
    </GuideShell>
  );
}
