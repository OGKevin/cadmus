"use client";

import { useTranslations } from "next-intl";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { diagramAssetUrl } from "./media/diagram-assets.ts";
import { DOC_MEDIA_ATTRIBUTE, DOC_MEDIA_DIAGRAM } from "./media/markers.ts";
import { MediaViewer } from "./media/media-viewer.tsx";
import { useMediaTrigger } from "./media/trigger.ts";

export type MermaidDiagramProps = {
  "data-chart": string;
  "data-diagram-id"?: string;
};

/**
 * Mermaid reads DOM globals when its module loads, so a static import would
 * break server rendering of the static export.
 */
async function loadMermaid() {
  const { default: mermaid } = await import("mermaid");
  return mermaid;
}

function prefersDark(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  const root = document.documentElement;
  const mode = root.dataset.mode ?? root.getAttribute("data-theme");
  if (mode === "dark") {
    return true;
  }
  if (mode === "light") {
    return false;
  }
  if (root.classList.contains("dark")) {
    return true;
  }
  if (root.classList.contains("light")) {
    return false;
  }
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

/** Keep the rendered diagram at its natural size, shrinking only to fit. */
function preparePageSvg(svg: string): string {
  return svg.replace(/<svg\b[^>]*>/i, (tag) => {
    const viewBox = tag.match(/\bviewBox=["']([^"']+)["']/i)?.[1];
    const parts = viewBox
      ?.trim()
      .split(/[\s,]+/)
      .map(Number);
    const width = parts?.length === 4 ? parts[2] : undefined;
    const height = parts?.length === 4 ? parts[3] : undefined;
    let next = tag
      .replace(/\swidth=("[^"]*"|'[^']*')/gi, "")
      .replace(/\sheight=("[^"]*"|'[^']*')/gi, "")
      .replace(/\spreserveAspectRatio=("[^"]*"|'[^']*')/gi, "");
    next = next.replace(
      /\sstyle=("([^"]*)"|'([^']*)')/i,
      (_match, _quoted: string, doubleValue?: string, singleValue?: string) => {
        const cleaned = (doubleValue ?? singleValue ?? "")
          .replace(/(?:^|;)\s*max-width\s*:[^;]+/gi, "")
          .trim();
        return cleaned ? ` style="${cleaned}"` : "";
      },
    );
    if (width && height) {
      next = next.replace(
        /^<svg\b/i,
        `<svg width="${width}" height="${height}" preserveAspectRatio="xMidYMid meet"`,
      );
    }
    return next;
  });
}

function cleanText(value: string): string {
  return value
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function diagramTextFromSvg(svg: string): string {
  return [...svg.matchAll(/<text\b[^>]*>([\s\S]*?)<\/text>/gi)]
    .map((match) => cleanText(match[1] ?? ""))
    .filter(Boolean)
    .join(", ");
}

function diagramTextFromChart(chart: string): string {
  const labels = [...chart.matchAll(/"([^"]+)"/g)]
    .map((match) => cleanText(match[1] ?? ""))
    .filter(Boolean);
  return [...new Set(labels)].join(", ");
}

function shortSummary(text: string): string {
  return text.length > 80 ? `${text.slice(0, 77)}…` : text;
}

export function MermaidDiagram({
  "data-chart": chart,
  "data-diagram-id": diagramId,
}: MermaidDiagramProps) {
  const t = useTranslations("guideMedia");
  const reactId = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const [open, setOpen] = useState(false);
  const [svg, setSvg] = useState("");
  const triggerRef = useRef<HTMLDivElement>(null);
  const trigger = useMediaTrigger(() => setOpen(true));
  const descriptionId = `${reactId}-diagram-text`;

  const description = useMemo(
    () => (svg ? diagramTextFromSvg(svg) : diagramTextFromChart(chart)),
    [chart, svg],
  );
  const summary = shortSummary(description);

  useEffect(() => {
    let active = true;
    let generation = 0;
    let renderedTheme: "dark" | "default" | null = null;

    async function render() {
      const theme = prefersDark() ? "dark" : "default";
      renderedTheme = theme;
      const current = ++generation;
      const mermaid = await loadMermaid();
      mermaid.initialize({
        startOnLoad: false,
        securityLevel: "strict",
        theme,
        flowchart: { useMaxWidth: false },
        sequence: { useMaxWidth: false },
      });
      try {
        const result = await mermaid.render(
          `cadmus-guide-${reactId}-${current}`,
          chart,
        );
        if (active && current === generation) {
          setSvg(preparePageSvg(result.svg));
        }
      } catch {
        if (active && current === generation) {
          setSvg("");
        }
      }
    }

    function onThemeChange() {
      const theme = prefersDark() ? "dark" : "default";
      if (theme !== renderedTheme) {
        void render();
      }
    }

    void render();
    const observer = new MutationObserver(onThemeChange);
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["class", "data-mode", "data-theme", "style"],
    });
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    media.addEventListener("change", onThemeChange);

    return () => {
      active = false;
      observer.disconnect();
      media.removeEventListener("change", onThemeChange);
    };
  }, [chart, reactId]);

  const fallbackAlt = t("diagramAlt", {
    name: summary || t("diagramTitle"),
  });

  return (
    <div
      className="mermaid-diagram relative my-4"
      data-mermaid-diagram=""
      {...{ [DOC_MEDIA_ATTRIBUTE]: DOC_MEDIA_DIAGRAM }}
    >
      {svg ? (
        <>
          <div
            ref={triggerRef}
            role="button"
            tabIndex={0}
            aria-label={
              summary
                ? t("openDiagramWithName", { name: summary })
                : t("openDiagram")
            }
            aria-describedby={description ? descriptionId : undefined}
            className="cursor-zoom-in rounded-lg focus:outline-none focus-visible:outline-solid focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-kumo-brand"
            {...trigger}
            dangerouslySetInnerHTML={{ __html: svg }}
          />
          {description ? (
            <span id={descriptionId} className="sr-only">
              {description}
            </span>
          ) : null}
          <MediaViewer
            open={open}
            onOpenChange={setOpen}
            media={{ kind: "diagram", svg }}
            triggerRef={triggerRef}
          />
        </>
      ) : diagramId ? (
        <picture className="block">
          <source
            media="(prefers-color-scheme: dark)"
            srcSet={diagramAssetUrl(diagramId, "dark")}
          />
          <img
            className="mx-auto block h-auto max-w-full"
            src={diagramAssetUrl(diagramId, "light")}
            alt={fallbackAlt}
            draggable={false}
          />
        </picture>
      ) : (
        <pre className="my-0 overflow-x-auto rounded-lg border border-kumo-line bg-kumo-tint p-3 text-xs">
          <code>{chart}</code>
        </pre>
      )}
    </div>
  );
}
