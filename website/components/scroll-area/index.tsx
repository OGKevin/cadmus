"use client";

import { cn } from "@cloudflare/kumo";
import { type ComponentProps, type RefObject, useRef } from "react";
import { Scrollbar } from "@/components/scrollbar";

const GUTTER = 24;

/**
 * A scrolling region with auto-hiding scrollbars.
 *
 * Props go to the scrolling element except `className`, which styles the outer
 * box. `edge="gutter"` moves the vertical bar 24px outside the region, into
 * the page padding; `inside` keeps it within the region's own box. `bars="x"`
 * leaves the vertical bar out, for content that is only partly loaded, where
 * it would show a wrong position.
 */
export function ScrollArea({
  className,
  contentClassName,
  bars = "both",
  edge = "inside",
  headerHeight,
  scrollRef,
  children,
  ...props
}: ComponentProps<"div"> & {
  scrollRef?: RefObject<HTMLDivElement | null>;
  /** Height of a sticky header the vertical bar should start below. */
  headerHeight?: number;
  contentClassName?: string;
  bars?: "both" | "x";
  edge?: "inside" | "gutter";
}) {
  const localRef = useRef<HTMLDivElement>(null);
  const ref = scrollRef ?? localRef;
  return (
    <div className={cn("relative flex min-h-0 flex-col", className)}>
      <div
        {...props}
        ref={ref}
        className="min-h-0 flex-auto overflow-auto outline-none focus-visible:ring-2 focus-visible:ring-kumo-brand focus-visible:ring-inset"
      >
        {contentClassName !== undefined ? (
          <div className={contentClassName}>{children}</div>
        ) : (
          children
        )}
      </div>
      {bars === "both" ? (
        <Scrollbar
          scroller={ref}
          start={headerHeight}
          gutter={edge === "gutter" ? GUTTER : 0}
        />
      ) : null}
      <Scrollbar scroller={ref} axis="x" />
    </div>
  );
}
