import type { GuideNode, GuidePageNode } from "@/lib/guide/types";
import type { GuideSectionKey } from "@/lib/guide/types";

export function isFlatSection(id: GuideSectionKey): boolean {
  return id === "architectureDecisions" || id === "investigations";
}

export function flattenGuideNodes(
  nodes: readonly GuideNode[],
): GuidePageNode[] {
  const pages: GuidePageNode[] = [];
  for (const node of nodes) {
    if (node.type === "page") {
      pages.push(node);
    } else {
      if (node.index) pages.push(node.index);
      pages.push(...flattenGuideNodes(node.items));
    }
  }
  return pages;
}

export function findGuideNodePath(
  nodes: readonly GuideNode[],
  url: string,
  path: GuideNode[] = [],
): GuideNode[] {
  for (const node of nodes) {
    const next = [...path, node];
    if (node.type === "page" && node.url === url) {
      return next;
    }
    if (node.type === "folder") {
      if (node.index?.url === url) {
        return [...next, node.index];
      }
      const found = findGuideNodePath(node.items, url, next);
      if (found.length > 0) return found;
    }
  }
  return [];
}
