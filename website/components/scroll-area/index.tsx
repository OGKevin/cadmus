"use client";

import { ScrollArea as Primitive } from "@cloudflare/kumo/primitives/scroll-area";
import type { ComponentProps } from "react";

/** Margins, because the primitive sets the inset inline. */
const EDGE_CLASS = {
  gutter: "-mr-6 w-6",
  inside: "w-3",
};

/**
 * A scrolling region with the overlay scrollbar of the guide: a slim thumb that
 * appears while scrolling or when the pointer is near the edge.
 *
 * `edge="gutter"` puts the scrollbar in the 24px page padding beside the region,
 * so it never covers content; `inside` keeps it within the region's own box.
 */
export function ScrollArea({
  className = "",
  contentClassName,
  edge,
  children,
  ...viewport
}: Omit<ComponentProps<"div">, "className" | "style"> & {
  className?: string;
  contentClassName?: string;
  edge: keyof typeof EDGE_CLASS;
}) {
  return (
    <Primitive.Root className={`relative flex min-h-0 flex-col ${className}`}>
      <Primitive.Viewport
        className="min-h-0 flex-auto outline-none [overflow-anchor:inherit] focus-visible:ring-2 focus-visible:ring-kumo-brand focus-visible:ring-inset"
        {...viewport}
      >
        <Primitive.Content className={contentClassName} style={{ minWidth: 0 }}>
          {children}
        </Primitive.Content>
      </Primitive.Viewport>
      <Primitive.Scrollbar
        className={`group z-10 opacity-0 transition-opacity delay-500 duration-200 select-none hover:opacity-100 hover:delay-0 active:opacity-100 data-scrolling:opacity-100 data-scrolling:delay-0 motion-reduce:transition-none pointer-coarse:pointer-events-none ${EDGE_CLASS[edge]}`}
      >
        <Primitive.Thumb className="absolute right-0.5 w-1.5 rounded-full bg-(--text-color-kumo-subtle) opacity-60 group-hover:opacity-90" />
      </Primitive.Scrollbar>
    </Primitive.Root>
  );
}
