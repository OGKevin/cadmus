"use client";

import {
  SidebarTrigger,
  useSidebar as useKumoSidebar,
} from "@cloudflare/kumo/components/sidebar";
import { useLocale, useTranslations } from "next-intl";
import { useMemo, type CSSProperties, type ReactNode } from "react";
import * as PageTree from "fumadocs-core/page-tree";
import { DocsLayout, type DocsSlots } from "fumadocs-ui/layouts/docs";
import { AreaSwitcher } from "@/components/area-switcher/index";
import { LanguageSwitcher } from "@/components/language-switcher/index";
import { GuideSearch } from "@/components/guide/search/index";
import { GuideScrollbar } from "./scrollbar";
import {
  DocsSidebarConfigProvider,
  containsUrl,
  docsSidebarSlots,
  useDocsSidebarConfig,
  type DocsNavSection,
  type DocsSidebarConfig,
} from "./sidebar";
import { ThemeControl } from "./theme-control";

export type { DocsNavSection };

const LAYOUT_STYLE = {
  "--fd-header-height": "3.5rem",
  "--fd-docs-row-1": "3.5rem",
  "--fd-docs-row-2": "3.5rem",
  "--fd-docs-row-3": "calc(3.5rem + var(--fd-toc-popover-height))",
  gridTemplate: `"header header header" auto
"sidebar toc-popover toc" auto
"sidebar main toc" 1fr / auto minmax(0, 1fr) var(--fd-toc-width)`,
} as CSSProperties;

export type DocsFrameProps = {
  area: "docs" | "api";
  sections: readonly DocsNavSection[];
  /** Entry above the sections, for an area whose start page is in no section. */
  overview?: { label: string; url: string };
  currentUrl: string;
  children: ReactNode;
};

function NoNavTitle() {
  return null;
}

function DocsTopbar() {
  const t = useTranslations("guide");
  const locale = useLocale();
  const { area } = useDocsSidebarConfig();
  const { open, openMobile, isMobile } = useKumoSidebar();
  const label = isMobile
    ? t("openNavigation")
    : open
      ? t("collapseNavigation")
      : t("expandNavigation");

  return (
    <header className="docs-topbar sticky top-0 z-30 flex h-14 items-center gap-2 border-b border-kumo-line bg-kumo-base px-3 [grid-area:header]">
      <SidebarTrigger
        aria-label={label}
        aria-expanded={isMobile ? openMobile : open}
      />
      <AreaSwitcher current={area} />
      <div className="ml-auto flex items-center gap-2">
        <GuideSearch locale={locale} />
        <ThemeControl />
        <div className="docs-topbar-language">
          <LanguageSwitcher />
        </div>
      </div>
    </header>
  );
}

function buildTree(
  area: DocsFrameProps["area"],
  sections: readonly DocsNavSection[],
  currentUrl: string,
): PageTree.Root {
  const current = sections.find((section) =>
    containsUrl(section.nodes, currentUrl),
  );
  return {
    type: "root",
    $id: `${area}:${current?.id ?? "none"}`,
    name: area === "api" ? "Cadmus API" : "Cadmus",
    children: current?.nodes ?? [],
  };
}

const SLOTS: Partial<DocsSlots> = {
  navTitle: NoNavTitle,
  header: DocsTopbar,
  sidebar: docsSidebarSlots,
};

export function DocsFrame({
  area,
  sections,
  overview,
  currentUrl,
  children,
}: DocsFrameProps) {
  const tree = useMemo(
    () => buildTree(area, sections, currentUrl),
    [area, currentUrl, sections],
  );
  const config = useMemo<DocsSidebarConfig>(
    () => ({ area, sections, overview, currentUrl }),
    [area, sections, overview, currentUrl],
  );

  return (
    <DocsSidebarConfigProvider value={config}>
      <DocsLayout
        tree={tree}
        tabs={false}
        slots={SLOTS}
        containerProps={{
          className: "w-full min-w-0 flex-1",
          style: LAYOUT_STYLE,
        }}
        searchToggle={{ enabled: false }}
        themeSwitch={{ enabled: false }}
      >
        <GuideScrollbar />
        {children}
      </DocsLayout>
    </DocsSidebarConfigProvider>
  );
}
