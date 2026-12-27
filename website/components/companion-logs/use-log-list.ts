"use client";

import { useVirtualizer } from "@tanstack/react-virtual";
import {
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { LogDirection, LogFile, LogFilter } from "@/lib/companion";
import {
  LOG_PAGE_LIMIT,
  anchorScrollTop,
  appendPage,
  backwardPage,
  forwardPage,
  formatSnapshotTime,
  newerCursor,
  olderCursor,
  prependPage,
  startWindow,
  windowLines,
  type LogWindow,
} from "@/lib/companion-logs";
import type { CompanionLogsApi } from "./api";
import { LOG_HEADER_HEIGHT } from "./log-table";
import { useFailureMessage } from "./use-failure-message";
import type { TouchGesture } from "./use-line-selection";

/** A jump starts at an edge of the log; the others go on from the window. */
type LoadMode = "jump" | "older" | "newer";

export type LoadState = {
  mode: LoadMode;
  direction: LogDirection;
  scanned: number;
  size: number;
};

/**
 * Distance from either end of the loaded lines, in pixels, that triggers
 * loading the next page there.
 */
const EDGE_LOAD_THRESHOLD = 32;

/**
 * The loaded window of a log, its virtual list, and the paging that fills it.
 * Keeps the viewport anchored while older or newer pages are prepended or
 * appended.
 */
export function useLogList({
  token,
  log,
  api,
  filter,
  onTokenRejected,
  scrollRef,
  touchGesture,
}: {
  token?: string;
  log: LogFile;
  api: CompanionLogsApi;
  filter: LogFilter;
  onTokenRejected?: () => void;
  scrollRef: RefObject<HTMLDivElement | null>;
  touchGesture: RefObject<TouchGesture | null>;
}) {
  const handleFailure = useFailureMessage(onTokenRejected);
  const [logWindow, setWindow] = useState<LogWindow | null>(null);
  const [busy, setBusy] = useState<LoadState | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [snapshot, setSnapshot] = useState<string | null>(null);
  /** The load that Stop or an error ended early, as Continue resumes it. */
  const [interrupted, setInterrupted] = useState<Pick<
    LoadState,
    "mode" | "direction"
  > | null>(null);
  const windowRef = useRef<LogWindow | null>(null);
  const loadGeneration = useRef(0);
  const loadAbort = useRef<AbortController | null>(null);
  const scrollIntent = useRef<"end" | "start" | null>("end");
  const settling = useRef(false);
  const pendingAnchor = useRef<{
    offset: number;
    viewportOffset: number;
  } | null>(null);
  const cancelPlacement = useRef<() => void>(() => {});
  const lastScrollTop = useRef(0);
  const widthRef = useRef(0);

  const showWindow = useCallback((next: LogWindow) => {
    windowRef.current = next;
    setWindow(next);
  }, []);

  const lines = useMemo(
    () => (logWindow ? windowLines(logWindow) : []),
    [logWindow],
  );
  /** The lines on screen; `windowRef` can already hold the next ones. */
  const linesRef = useRef(lines);
  const getItemKey = useCallback(
    (index: number) => lines[index]?.offset ?? index,
    [lines],
  );
  const virtualizer = useVirtualizer({
    count: lines.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 22,
    overscan: 10,
    getItemKey,
    scrollMargin: LOG_HEADER_HEIGHT,
    scrollPaddingStart: LOG_HEADER_HEIGHT,
  });

  /** Remembers the first visible line, to keep it in place when rows change. */
  const anchorView = useCallback(() => {
    const scroller = scrollRef.current;
    if (!scroller || settling.current || pendingAnchor.current) return;
    const first = virtualizer.getVirtualItemForOffset(scroller.scrollTop);
    const line = first ? linesRef.current[first.index] : undefined;
    if (!first || !line) return;
    pendingAnchor.current = {
      offset: line.offset,
      viewportOffset: first.start - scroller.scrollTop,
    };
  }, [virtualizer, scrollRef]);

  const placeAnchor = useCallback(() => {
    cancelPlacement.current();
    const anchor = pendingAnchor.current;
    if (!anchor) return;
    settling.current = true;
    let frame = 0;
    let attempts = 0;
    let previousTarget = -1;
    let previousTotal = -1;
    let stable = 0;
    const step = () => {
      const element = scrollRef.current;
      if (!element) {
        settling.current = false;
        return;
      }
      const index = linesRef.current.findIndex(
        (line) => line.offset === anchor.offset,
      );
      const placement =
        index < 0 ? undefined : virtualizer.getOffsetForIndex(index, "start");
      if (!placement) {
        settling.current = false;
        pendingAnchor.current = null;
        return;
      }
      const total = virtualizer.getTotalSize();
      const max = Math.max(total + LOG_HEADER_HEIGHT - element.clientHeight, 0);
      const target = Math.min(
        Math.max(
          anchorScrollTop(
            placement[0] + LOG_HEADER_HEIGHT,
            anchor.viewportOffset,
          ),
          0,
        ),
        max,
      );
      const targetChanged = Math.abs(target - previousTarget) >= 1;
      const scrollMismatch =
        touchGesture.current === null &&
        Math.abs(element.scrollTop - target) >= 1;
      if (targetChanged || scrollMismatch) {
        element.scrollTop = target;
      }
      const settled =
        !targetChanged &&
        Math.abs(total - previousTotal) < 1 &&
        (touchGesture.current !== null ||
          Math.abs(element.scrollTop - target) < 1);
      previousTarget = target;
      previousTotal = total;
      stable = settled ? stable + 1 : 0;
      attempts += 1;
      if (stable < 4 && attempts < 60) {
        frame = requestAnimationFrame(step);
      } else {
        settling.current = false;
        pendingAnchor.current = null;
      }
    };
    cancelPlacement.current = () => {
      cancelAnimationFrame(frame);
      settling.current = false;
      cancelPlacement.current = () => {};
    };
    step();
  }, [virtualizer, scrollRef, touchGesture]);

  /** Measures every row again after a change of width, wrapping or columns. */
  const remeasure = useCallback(() => {
    const scroller = scrollRef.current;
    if (!scroller) return;
    anchorView();
    virtualizer.measure();
    for (const node of scroller.querySelectorAll("[data-log-offset]")) {
      virtualizer.measureElement(node);
    }
    placeAnchor();
  }, [anchorView, placeAnchor, virtualizer, scrollRef]);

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

  const abortLoad = useCallback(() => {
    loadGeneration.current += 1;
    loadAbort.current?.abort();
    loadAbort.current = null;
  }, []);

  const runLoad = useCallback(
    async (mode: LoadMode, direction: LogDirection) => {
      if (!token) return;
      abortLoad();
      const generation = loadGeneration.current;
      const abort = new AbortController();
      loadAbort.current = abort;
      const backward = direction === "backward";
      const existing = mode === "jump" ? null : windowRef.current;
      const startCursor =
        mode === "jump"
          ? null
          : existing
            ? backward
              ? olderCursor(existing)
              : newerCursor(existing)
            : null;
      if (mode !== "jump" && startCursor === null) return;
      setError(null);
      setInterrupted(null);
      if (mode === "jump") {
        pendingAnchor.current = null;
        scrollIntent.current = backward ? "end" : "start";
      } else if (linesRef.current.length > 0) {
        scrollIntent.current = null;
      }
      let resumeMode = mode;
      setBusy({
        mode: resumeMode,
        direction,
        scanned:
          mode === "jump" ? (backward ? log.size : 0) : (startCursor ?? 0),
        size: log.size,
      });
      let working = existing;
      let cursor = startCursor ?? 0;
      let fromEnd = mode === "jump" && backward;
      let gathered = 0;
      try {
        for (;;) {
          const page = await api.readLogPage(
            token,
            {
              logId: log.id,
              fromEnd,
              cursor,
              direction,
              limit: LOG_PAGE_LIMIT,
              filter,
            },
            abort.signal,
          );
          if (abort.signal.aborted || generation !== loadGeneration.current) {
            return;
          }
          fromEnd = false;
          const entry = backward ? backwardPage(page) : forwardPage(page);
          gathered += entry.page.lines.length;
          working = working
            ? backward
              ? prependPage(working, entry)
              : appendPage(working, entry)
            : startWindow(entry);
          resumeMode = backward ? "older" : "newer";
          setBusy({
            mode: resumeMode,
            direction,
            scanned: page.scannedTo,
            size: page.size,
          });
          if (scrollIntent.current === null) anchorView();
          showWindow(working);
          if (!page.partial || gathered >= LOG_PAGE_LIMIT) break;
          const next = backward ? entry.olderCursor : entry.newerCursor;
          if (next === null) break;
          cursor = next;
        }
        setSnapshot(formatSnapshotTime(new Date()));
      } catch (cause) {
        if (abort.signal.aborted || generation !== loadGeneration.current) {
          return;
        }
        setError(handleFailure(cause));
        setInterrupted({ mode: resumeMode, direction });
      } finally {
        if (generation === loadGeneration.current) {
          loadAbort.current = null;
          setBusy(null);
        }
      }
    },
    [
      token,
      log.id,
      log.size,
      filter,
      handleFailure,
      api,
      abortLoad,
      anchorView,
      showWindow,
    ],
  );

  const loadEnd = useCallback(() => {
    void runLoad("jump", "backward");
  }, [runLoad]);

  const loadStart = useCallback(() => {
    void runLoad("jump", "forward");
  }, [runLoad]);

  /** Loads the next page when the user scrolls towards an end and reaches it. */
  const loadAtEdge = useCallback(() => {
    const scroller = scrollRef.current;
    if (!scroller) return;
    const above = scroller.scrollTop;
    const moved = above - lastScrollTop.current;
    lastScrollTop.current = above;
    const current = windowRef.current;
    if (
      !current ||
      settling.current ||
      loadAbort.current !== null ||
      touchGesture.current !== null
    ) {
      return;
    }
    const below = scroller.scrollHeight - scroller.clientHeight - above;
    if (
      moved < 0 &&
      above <= EDGE_LOAD_THRESHOLD &&
      olderCursor(current) !== null
    ) {
      void runLoad("older", "backward");
    } else if (
      moved > 0 &&
      below <= EDGE_LOAD_THRESHOLD &&
      newerCursor(current) !== null
    ) {
      void runLoad("newer", "forward");
    }
  }, [runLoad, scrollRef, touchGesture]);

  function stopLoad() {
    if (busy && loadAbort.current) setInterrupted(busy);
    abortLoad();
    setBusy(null);
  }

  function continueLoad() {
    if (interrupted === null) return;
    void runLoad(interrupted.mode, interrupted.direction);
  }

  useEffect(() => {
    windowRef.current = null;
    setWindow(null);
    pendingAnchor.current = null;
  }, [filter]);

  useEffect(() => {
    void runLoad("jump", "backward");
  }, [runLoad]);

  useEffect(
    () => () => {
      abortLoad();
    },
    [abortLoad],
  );

  useEffect(() => {
    const intent = scrollIntent.current;
    if (!intent || lines.length === 0) return;
    settling.current = true;
    let frame = 0;
    let attempts = 0;
    let previousTarget = -1;
    const step = () => {
      const element = scrollRef.current;
      if (!element) {
        settling.current = false;
        return;
      }
      const max = element.scrollHeight - element.clientHeight;
      const target = intent === "start" ? 0 : max;
      element.scrollTop = target;
      const settled =
        Math.abs(target - previousTarget) < 1 &&
        Math.abs(element.scrollTop - target) < 1;
      previousTarget = target;
      attempts += 1;
      if (!settled && attempts < 12) {
        frame = requestAnimationFrame(step);
      } else {
        settling.current = false;
        scrollIntent.current = null;
      }
    };
    step();
    return () => {
      cancelAnimationFrame(frame);
      settling.current = false;
    };
  }, [lines, scrollRef]);

  useLayoutEffect(() => {
    linesRef.current = lines;
    placeAnchor();
    return () => cancelPlacement.current();
  }, [lines, placeAnchor]);

  return {
    lines,
    virtualizer,
    busy,
    error,
    snapshot,
    loadEnd,
    loadStart,
    loadAtEdge,
    remeasure,
    stopLoad,
    continueLoad: interrupted === null ? null : continueLoad,
    /** The whole log was searched and no line matches. */
    empty:
      logWindow !== null &&
      lines.length === 0 &&
      busy === null &&
      interrupted === null,
  };
}
