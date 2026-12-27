"use client";

import { cn } from "@cloudflare/kumo";
import type { ComponentProps, RefObject } from "react";
import { Scrollbar } from "./index";

/** Scrolls its children in both directions with auto-hiding scrollbars. */
export function ScrollArea({
  scrollRef,
  className,
  headerHeight,
  ...props
}: ComponentProps<"div"> & {
  scrollRef: RefObject<HTMLDivElement | null>;
  /** Height of a sticky header the vertical bar should start below. */
  headerHeight?: number;
}) {
  return (
    <div className={cn("relative min-h-0", className)}>
      <div {...props} ref={scrollRef} className="size-full overflow-auto" />
      <Scrollbar scroller={scrollRef} start={headerHeight} />
      <Scrollbar scroller={scrollRef} axis="x" />
    </div>
  );
}
