"use client";

import { type Range, useVirtualizer } from "@tanstack/react-virtual";
import { type RefObject, useCallback, useLayoutEffect, useRef } from "react";
import type { LogLine } from "@/lib/companion";

export const LOG_HEADER_HEIGHT = 25;

/** Height of the row at an end of the loaded lines that has more to load. */
export const LOG_EDGE_HEIGHT = 32;

/** Height of a line that is neither wrapped nor open. */
export const LOG_ROW_HEIGHT = 22;

/**
 * Lines drawn beyond each side of the visible ones. The browser scrolls
 * without waiting for the page to draw, so a fast scroll shows blank space
 * once it passes them.
 */
const OVERSCAN = 50;

/**
 * Lines added or removed together. A change of rows lays the whole table out
 * again, so most scroll steps should change none.
 */
const BLOCK = 25;

/** The lines to draw: the visible ones and the overscan, in whole blocks. */
function blockRange({ startIndex, endIndex, overscan, count }: Range) {
  const first = Math.max(
    0,
    Math.floor((startIndex - overscan) / BLOCK) * BLOCK,
  );
  const end = Math.min(
    count,
    Math.ceil((endIndex + 1 + overscan) / BLOCK) * BLOCK,
  );
  return Array.from({ length: end - first }, (_, index) => first + index);
}

/** Where the list is, shared by the paging and the virtual list. */
export type LogPlace = {
  /** The end of the log a jump still has to scroll to, once it has lines. */
  jumpTarget: RefObject<"end" | "start" | null>;
  /** The last scroll position known to the paging. */
  lastScrollTop: RefObject<number>;
};

/**
 * The virtual list of the loaded lines. Only the table uses it, so scrolling
 * renders the table and nothing around it.
 *
 * The virtualizer keeps the line being read in place while pages are added at
 * either end (`anchorTo`). The negative `scrollEndThreshold` stops it from
 * following the end of the list when a row there grows, for example when its
 * details open.
 */
export function useVirtualLines({
  lines,
  hasOlder,
  scrollRef,
  place: { jumpTarget, lastScrollTop },
}: {
  lines: LogLine[];
  hasOlder: boolean;
  scrollRef: RefObject<HTMLDivElement | null>;
  place: LogPlace;
}) {
  const widthRef = useRef(0);
  const getItemKey = useCallback(
    (index: number) => lines[index]?.offset ?? index,
    [lines],
  );
  const virtualizer = useVirtualizer({
    count: lines.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => LOG_ROW_HEIGHT,
    overscan: OVERSCAN,
    rangeExtractor: blockRange,
    getItemKey,
    scrollMargin: LOG_HEADER_HEIGHT + (hasOlder ? LOG_EDGE_HEIGHT : 0),
    scrollPaddingStart: LOG_HEADER_HEIGHT,
    anchorTo: "end",
    scrollEndThreshold: -1,
  });

  /**
   * Measures every row again after a change of width, wrapping or columns, and
   * keeps the first visible line, or either end of the list, on screen.
   */
  const remeasure = useCallback(() => {
    const scroller = scrollRef.current;
    if (!scroller) return;
    const top = scroller.scrollTop;
    const first = virtualizer.getVirtualItemForOffset(top + LOG_HEADER_HEIGHT);
    const atEnd = virtualizer.isAtEnd(1);
    virtualizer.measure();
    for (const node of scroller.querySelectorAll("[data-log-offset]")) {
      virtualizer.measureElement(node);
    }
    if (!first || top === 0) return;
    if (atEnd) virtualizer.scrollToEnd();
    else virtualizer.scrollToIndex(first.index, { align: "start" });
  }, [virtualizer, scrollRef]);

  useLayoutEffect(() => {
    const element = scrollRef.current;
    if (!element) return;
    const update = () => {
      const width = element.clientWidth;
      if (width === widthRef.current) return;
      widthRef.current = width;
      remeasure();
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, [remeasure, scrollRef]);

  /**
   * Runs after the virtualizer has moved the list for the new lines. That move
   * is not the reader's, so it must not count as scrolling towards an end.
   */
  const settleLines = useCallback(() => {
    const scroller = scrollRef.current;
    const target = jumpTarget.current;
    if (!scroller || lines.length === 0) return;
    jumpTarget.current = null;
    if (target === "end") virtualizer.scrollToEnd();
    else if (target === "start") virtualizer.scrollToOffset(0);
    lastScrollTop.current = scroller.scrollTop;
  }, [lines, virtualizer, scrollRef, jumpTarget, lastScrollTop]);

  useLayoutEffect(settleLines, [settleLines]);

  return { virtualizer, remeasure };
}
