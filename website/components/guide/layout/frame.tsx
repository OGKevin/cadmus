"use client";

import {
  SidebarTrigger,
  useSidebar as useKumoSidebar,
} from "@cloudflare/kumo/components/sidebar";
import { useTranslations } from "next-intl";
import { useMemo, type CSSProperties, type ReactNode } from "react";
import * as PageTree from "fumadocs-core/page-tree";
import { DocsLayout, type DocsSlots } from "fumadocs-ui/layouts/docs";
import { Scrollbar } from "@/components/scrollbar/index";
import { SiteTopbar } from "@/components/site-header/index";
import {
  DocsSidebarConfigProvider,
  containsUrl,
  docsSidebarSlots,
  useDocsSidebarConfig,
  type DocsNavSection,
  type DocsSidebarConfig,
} from "./sidebar";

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
  const { area } = useDocsSidebarConfig();
  const { open, openMobile, isMobile } = useKumoSidebar();
  const label = isMobile
    ? t("openNavigation")
    : open
      ? t("collapseNavigation")
      : t("expandNavigation");

  return (
    <SiteTopbar
      current={area}
      className="docs-topbar [grid-area:header]"
      sidebarTrigger={
        <SidebarTrigger
          aria-label={label}
          aria-expanded={isMobile ? openMobile : open}
        />
      }
    />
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
        <Scrollbar />
        {children}
      </DocsLayout>
    </DocsSidebarConfigProvider>
  );
}
