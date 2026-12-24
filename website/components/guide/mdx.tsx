import type { ComponentPropsWithoutRef, ElementType } from "react";
import {
  CalloutContainer,
  CalloutDescription,
  CalloutTitle,
} from "fumadocs-ui/components/callout";
import defaultMdxComponents from "fumadocs-ui/mdx";
import type { Components } from "fumadocs-core/utils/hast-to-jsx";
import { DocZoomImage } from "./media/doc-image.tsx";
import { MermaidDiagram } from "./mermaid.tsx";

export type CalloutLabels = {
  note: string;
  tip: string;
  important: string;
  warning: string;
  caution: string;
};

const DEFAULT_LABELS: CalloutLabels = {
  note: "Note",
  tip: "Tip",
  important: "Important",
  warning: "Warning",
  caution: "Caution",
};

type CalloutKind = "note" | "tip" | "important" | "warning" | "caution";

const CALLOUT_KINDS: Record<string, CalloutKind> = {
  info: "note",
  note: "note",
  idea: "tip",
  tip: "tip",
  important: "important",
  warning: "warning",
  warn: "warning",
  error: "caution",
  caution: "caution",
};

const CALLOUT_TYPES: Record<
  CalloutKind,
  "info" | "idea" | "warning" | "error" | "success"
> = {
  note: "info",
  tip: "idea",
  important: "info",
  warning: "warning",
  caution: "error",
};

function ImportantIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      className="size-5 -me-0.5 stroke-(--callout-color) text-(--callout-color)"
    >
      <circle cx="12" cy="12" r="10" />
      <path d="M12 8v4" />
      <path d="M12 16h.01" />
    </svg>
  );
}

function makeCallout(labels: CalloutLabels) {
  return function Callout({
    type,
    children,
  }: {
    type?: string;
    children?: React.ReactNode;
  }) {
    const kind = CALLOUT_KINDS[type ?? "info"] ?? "note";
    return (
      <CalloutContainer
        type={CALLOUT_TYPES[kind]}
        icon={kind === "important" ? <ImportantIcon /> : undefined}
        style={
          kind === "important"
            ? ({
                "--callout-color": "var(--color-fd-ring)",
              } as React.CSSProperties)
            : undefined
        }
      >
        <CalloutTitle>{labels[kind]}</CalloutTitle>
        <CalloutDescription>{children}</CalloutDescription>
      </CalloutContainer>
    );
  };
}

function Details({ className, ...props }: ComponentPropsWithoutRef<"details">) {
  const classes = className
    ? `group my-4 overflow-hidden rounded-lg ring ring-kumo-line ${className}`
    : "group my-4 overflow-hidden rounded-lg ring ring-kumo-line";
  return <details {...props} className={classes} />;
}

function Summary({ className, ...props }: ComponentPropsWithoutRef<"summary">) {
  const classes = className
    ? `cursor-pointer select-none bg-kumo-tint px-3 py-2 text-kumo-default ${className}`
    : "cursor-pointer select-none bg-kumo-tint px-3 py-2 text-kumo-default";
  return <summary {...props} className={classes} />;
}

export function getGuideComponents(
  labels: CalloutLabels = DEFAULT_LABELS,
): Partial<Components> {
  return {
    ...defaultMdxComponents,
    Callout: makeCallout(labels),
    MermaidDiagram,
    img: DocZoomImage as ElementType<ComponentPropsWithoutRef<"img">>,
    details: Details as ElementType<ComponentPropsWithoutRef<"details">>,
    summary: Summary as ElementType<ComponentPropsWithoutRef<"summary">>,
  } as Partial<Components>;
}
