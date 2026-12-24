import { getTranslations } from "next-intl/server";
import type { GuideNode } from "@/lib/guide/types";
import { getGuidePages, getGuideSections } from "@/lib/guide";
import { findGuideNodePath } from "./sections";
import type { GuideSectionKey } from "@/lib/guide/types";

type Crumb = { name: string; url?: string; current?: boolean };

function normalize(url: string): string {
  return url.length > 1 && url.endsWith("/") ? url.slice(0, -1) : url;
}

export async function GuideBreadcrumbs({
  locale,
  currentPath,
}: {
  locale: string;
  currentPath: string;
}) {
  const pages = getGuidePages(locale);
  const sections = getGuideSections(locale);
  const page = pages.find(
    (candidate) => normalize(candidate.url) === normalize(currentPath),
  );
  let section = page
    ? sections.find((item) => item.id === page.section)
    : undefined;
  let path: GuideNode[] =
    section && page ? findGuideNodePath(section.items, page.url) : [];
  let fallbackLabel = page?.label;

  if (!page) {
    for (const candidate of sections) {
      const found = findGuideNodePath(candidate.items, currentPath);
      const last = found.at(-1);
      if (
        last?.type === "page" &&
        normalize(last.url) === normalize(currentPath)
      ) {
        section = candidate;
        path = found;
        fallbackLabel = last.label;
        break;
      }
    }
  }
  if (!section && !fallbackLabel) {
    return null;
  }

  const t = await getTranslations({ locale, namespace: "guide" });
  const labels = t.raw("sections") as Record<GuideSectionKey, string>;
  const crumbs: Crumb[] = section ? [{ name: labels[section.id] }] : [];
  path.forEach((node, index) => {
    if (node.type === "folder") {
      const next = path[index + 1];
      if (node.index && next?.type === "page" && node.index.url === next.url) {
        return;
      }
      crumbs.push({ name: node.label, url: node.index?.url });
      return;
    }
    crumbs.push({
      name: node.label,
      url: node.url,
      current: index === path.length - 1,
    });
  });

  if (crumbs.length === 0) {
    crumbs.push({ name: fallbackLabel ?? "", current: true });
  }

  return (
    <nav
      aria-label={t("breadcrumb")}
      className="flex flex-wrap items-center gap-1.5 text-sm text-fd-muted-foreground"
    >
      {crumbs.map((crumb, index) => (
        <span
          className="flex items-center gap-1.5"
          key={`${crumb.name}-${index}`}
        >
          {index > 0 ? (
            <svg
              aria-hidden
              viewBox="0 0 16 16"
              className="size-3 shrink-0"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
            >
              <path d="m6 4 4 4-4 4" strokeLinecap="round" />
            </svg>
          ) : null}
          {crumb.url && !crumb.current ? (
            <a href={crumb.url} className="hover:text-fd-foreground">
              {crumb.name}
            </a>
          ) : (
            <span
              className={
                crumb.current ? "font-medium text-fd-primary" : undefined
              }
            >
              {crumb.name}
            </span>
          )}
        </span>
      ))}
    </nav>
  );
}
