"use client";

import {
  type PointerEvent as ReactPointerEvent,
  type RefObject,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { LogLine } from "@/lib/companion";
import { copyText, offsetRange } from "@/lib/companion-logs";
import { useCopied } from "./use-copied";

/** One touch gesture that may select the lines it passes. */
export type TouchGesture = {
  pointerId: number;
  x: number;
  y: number;
  anchor: number;
  last: number;
  checkbox: boolean;
  select: boolean;
  moved: boolean;
};

/** Movement, in pixels, that turns a touch into a swipe. */
const TOUCH_SLOP = 10;

/** Distance from the list edge, in pixels, that scrolls while swiping. */
const TOUCH_SCROLL_EDGE = 48;

/** Pixels per tick the list scrolls while a finger rests near its edge. */
const TOUCH_SCROLL_STEP = 14;

function applyOffsets(
  current: Set<number>,
  offsets: number[],
  select: boolean,
): Set<number> {
  const next = new Set(current);
  for (const offset of offsets) {
    if (select) next.add(offset);
    else next.delete(offset);
  }
  return next;
}

function offsetAtPoint(x: number, y: number): number | null {
  const row = document
    .elementFromPoint(x, y)
    ?.closest<HTMLElement>("[data-log-offset]");
  const value = Number(row?.dataset.logOffset);
  return Number.isFinite(value) ? value : null;
}

/**
 * Line selection for the log list: pick by click, drag or shift-click, and by
 * touch swipe with edge auto-scroll. Copies the picked lines.
 */
export function useLineSelection({
  lines,
  scrollRef,
  touchGesture,
  locked,
}: {
  lines: LogLine[];
  scrollRef: RefObject<HTMLDivElement | null>;
  touchGesture: RefObject<TouchGesture | null>;
  locked: boolean;
}) {
  const [selecting, setSelecting] = useState(false);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [copiedPicked, setCopiedPicked] = useCopied<number>();
  const selectionAnchor = useRef<number | null>(null);
  const dragSelect = useRef(true);
  const dragging = useRef(false);
  const pointerAt = useRef<{ x: number; y: number } | null>(null);
  const autoScrollDir = useRef(0);
  const autoScrollTimer = useRef<number | null>(null);

  const pickedLines = useMemo(
    () => lines.filter((line) => picked.has(line.offset)),
    [lines, picked],
  );

  useEffect(() => {
    function endDrag() {
      dragging.current = false;
    }
    window.addEventListener("pointerup", endDrag);
    window.addEventListener("pointercancel", endDrag);
    return () => {
      window.removeEventListener("pointerup", endDrag);
      window.removeEventListener("pointercancel", endDrag);
    };
  }, []);

  useEffect(
    () => () => {
      if (autoScrollTimer.current !== null) {
        window.clearInterval(autoScrollTimer.current);
        autoScrollTimer.current = null;
      }
    },
    [],
  );

  const togglePicked = useCallback((offset: number) => {
    selectionAnchor.current = offset;
    setPicked((current) =>
      applyOffsets(current, [offset], !current.has(offset)),
    );
  }, []);

  const extendSelection = useCallback(
    (offset: number) => {
      const anchor = selectionAnchor.current;
      if (!dragging.current || anchor === null) return;
      const offsets = offsetRange(lines, anchor, offset);
      setPicked((current) =>
        applyOffsets(current, offsets, dragSelect.current),
      );
    },
    [lines],
  );

  function toggleSelecting() {
    setSelecting((current) => !current);
    setPicked(new Set());
    setCopiedPicked(null);
    selectionAnchor.current = null;
    dragging.current = false;
    touchGesture.current = null;
    setAutoScroll(0);
  }

  function selectUpTo(gesture: TouchGesture, offset: number) {
    const offsets = offsetRange(lines, gesture.last, offset);
    gesture.last = offset;
    if (offsets.length === 0) return;
    setPicked((current) => applyOffsets(current, offsets, gesture.select));
  }

  function setAutoScroll(dir: number) {
    autoScrollDir.current = dir;
    if (dir === 0) {
      if (autoScrollTimer.current !== null) {
        window.clearInterval(autoScrollTimer.current);
        autoScrollTimer.current = null;
      }
      return;
    }
    if (autoScrollTimer.current !== null) return;
    autoScrollTimer.current = window.setInterval(() => {
      const gesture = touchGesture.current;
      const point = pointerAt.current;
      const scroller = scrollRef.current;
      if (!gesture || !point || !scroller || autoScrollDir.current === 0) {
        setAutoScroll(0);
        return;
      }
      const before = scroller.scrollTop;
      scroller.scrollTop = before + autoScrollDir.current * TOUCH_SCROLL_STEP;
      if (scroller.scrollTop === before) {
        setAutoScroll(0);
        return;
      }
      if (!gesture.checkbox) return;
      const offset = offsetAtPoint(point.x, point.y);
      if (offset !== null) selectUpTo(gesture, offset);
    }, 16);
  }

  function updateAutoScroll(y: number) {
    const scroller = scrollRef.current;
    if (!scroller) return;
    const rect = scroller.getBoundingClientRect();
    if (y < rect.top + TOUCH_SCROLL_EDGE) setAutoScroll(-1);
    else if (y > rect.bottom - TOUCH_SCROLL_EDGE) setAutoScroll(1);
    else setAutoScroll(0);
  }

  function startTouch(
    event: ReactPointerEvent<HTMLDivElement>,
    offset: number,
    target: HTMLElement,
  ) {
    const checkbox = target.closest("[data-log-checkbox]") !== null;
    touchGesture.current = {
      pointerId: event.pointerId,
      x: event.clientX,
      y: event.clientY,
      anchor: offset,
      last: offset,
      checkbox,
      select: !picked.has(offset),
      moved: false,
    };
    if (checkbox) event.currentTarget.setPointerCapture(event.pointerId);
  }

  function onListPointerDown(event: ReactPointerEvent<HTMLDivElement>) {
    if (!selecting || locked) return;
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[data-log-offset]");
    const offset = Number(row?.dataset.logOffset);
    if (!row || !Number.isFinite(offset)) return;
    if (event.pointerType === "touch") {
      startTouch(event, offset, target);
      return;
    }
    event.preventDefault();
    if (event.shiftKey && selectionAnchor.current !== null) {
      const offsets = offsetRange(lines, selectionAnchor.current, offset);
      const select = !picked.has(offset);
      setPicked((current) => applyOffsets(current, offsets, select));
      return;
    }
    const select = !picked.has(offset);
    selectionAnchor.current = offset;
    dragSelect.current = select;
    dragging.current = true;
    setPicked((current) => applyOffsets(current, [offset], select));
  }

  function onListPointerMove(event: ReactPointerEvent<HTMLDivElement>) {
    const gesture = touchGesture.current;
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    if (!gesture.moved) {
      if (
        Math.abs(event.clientX - gesture.x) < TOUCH_SLOP &&
        Math.abs(event.clientY - gesture.y) < TOUCH_SLOP
      ) {
        return;
      }
      gesture.moved = true;
    }
    pointerAt.current = { x: event.clientX, y: event.clientY };
    if (!gesture.checkbox) return;
    updateAutoScroll(event.clientY);
    const offset = offsetAtPoint(event.clientX, event.clientY);
    if (offset !== null) selectUpTo(gesture, offset);
  }

  function endTouch(event: ReactPointerEvent<HTMLDivElement>, toggle: boolean) {
    const gesture = touchGesture.current;
    if (!gesture || event.pointerId !== gesture.pointerId) return;
    touchGesture.current = null;
    pointerAt.current = null;
    setAutoScroll(0);
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    if (toggle && !gesture.moved) {
      setPicked((current) =>
        applyOffsets(current, [gesture.anchor], !current.has(gesture.anchor)),
      );
    }
  }

  function onListPointerUp(event: ReactPointerEvent<HTMLDivElement>) {
    endTouch(event, true);
  }

  function onListPointerCancel(event: ReactPointerEvent<HTMLDivElement>) {
    endTouch(event, false);
  }

  async function copyPicked() {
    if (pickedLines.length === 0) return;
    const copied = await copyText(
      pickedLines.map((line) => line.text).join("\n"),
    );
    if (copied) setCopiedPicked(pickedLines.length);
  }

  return {
    selecting,
    picked,
    pickedLines,
    copiedPicked,
    togglePicked,
    extendSelection,
    toggleSelecting,
    copyPicked,
    onListPointerDown,
    onListPointerMove,
    onListPointerUp,
    onListPointerCancel,
  };
}
