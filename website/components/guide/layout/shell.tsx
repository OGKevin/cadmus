"use client";

import {
  BookOpenIcon,
  MagnifyingGlassIcon,
  ScalesIcon,
  WrenchIcon,
  type Icon,
} from "@phosphor-icons/react";
import { useMemo } from "react";
import * as PageTree from "fumadocs-core/page-tree";
import { usePathname } from "fumadocs-core/framework";
import type {
  GuideNode,
  GuidePageNode,
  GuideSectionKey,
} from "@/lib/guide/types";
import { DocsFrame, type DocsNavSection } from "./frame";
import type { GuideSectionView } from "./types";

export type GuideShellProps = {
  sections?: readonly GuideSectionView[];
  overview?: GuidePageNode;
  currentUrl?: string;
  children: React.ReactNode;
};

const SECTION_ICONS: Record<GuideSectionKey, Icon> = {
  userGuide: BookOpenIcon,
  contributorGuide: WrenchIcon,
  architectureDecisions: ScalesIcon,
  investigations: MagnifyingGlassIcon,
};

function pageNode(node: GuidePageNode): PageTree.Item {
  return {
    type: "page",
    name: node.label,
    url: node.url,
    $id: `page:${node.url}`,
  };
}

function treeNode(node: GuideNode, prefix: string): PageTree.Node | null {
  if (node.type === "page") {
    return { ...pageNode(node), $id: `${prefix}:${node.url}` };
  }
  const folder = node;
  const id = folder.index?.url ?? folder.label;
  const children = folder.items
    .map((item) => treeNode(item, `${prefix}:${id}`))
    .filter((item): item is PageTree.Node => item !== null);
  if (children.length === 0) {
    return folder.index
      ? { ...pageNode(folder.index), $id: `${prefix}:${id}` }
      : null;
  }
  return {
    type: "folder",
    $id: `${prefix}:${id}`,
    name: folder.label,
    index: folder.index ? pageNode(folder.index) : undefined,
    children,
    defaultOpen: true,
  };
}

function buildSections(
  sections: readonly GuideSectionView[],
  overview: GuidePageNode | undefined,
): DocsNavSection[] {
  const overviewNode = overview ? treeNode(overview, "overview") : null;
  return sections.map((section) => {
    const nodes = section.items
      .map((node) => treeNode(node, section.id))
      .filter((node): node is PageTree.Node => node !== null);
    if (section.id === "userGuide" && overviewNode) {
      nodes.unshift(overviewNode);
    }
    return {
      id: section.id,
      label: section.label,
      icon: SECTION_ICONS[section.id],
      nodes,
    };
  });
}

export function GuideShell({
  sections = [],
  overview,
  currentUrl,
  children,
}: GuideShellProps) {
  const pathname = usePathname();
  const navSections = useMemo(
    () => buildSections(sections, overview),
    [sections, overview],
  );
  const current = currentUrl || pathname;

  return (
    <DocsFrame area="docs" sections={navSections} currentUrl={current}>
      {children}
    </DocsFrame>
  );
}
