const basePath = process.env.NEXT_PUBLIC_BASE_PATH || "";

export type DiagramTheme = "light" | "dark";

export function diagramAssetUrl(id: string, theme: DiagramTheme): string {
  return `${basePath}/_shared/guide-diagrams/${id}-${theme}.png`;
}
