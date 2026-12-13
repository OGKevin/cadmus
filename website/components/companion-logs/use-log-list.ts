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
  estimateLogRowHeight,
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
import { useFailureMessage } from "./use-failure-message";
import type { TouchGesture } from "./use-line-selection";

type LoadState = {
  direction: LogDirection;
  scanned: number;
  size: number;
};

/**
 * Distance from the top of the loaded lines, in pixels, that triggers loading
 * the previous page.
 */
const OLDER_LOAD_THRESHOLD = 32;

/**
 * Shortest time a jump shows its locked, scanned state. A fast jump would
 * otherwise replace the window within a frame and read as a flicker.
 */
const MIN_JUMP_MS = 1000;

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
  const windowRef = useRef<LogWindow | null>(null);
  const loadGeneration = useRef(0);
  const loadAbort = useRef<AbortController | null>(null);
  const scrollIntent = useRef<"end" | "start" | null>("end");
  const settling = useRef(false);
  const pendingAnchor = useRef<{
    offset: number;
    viewportOffset: number;
  } | null>(null);
  const widthRef = useRef(0);

  const showWindow = useCallback((next: LogWindow) => {
    windowRef.current = next;
    setWindow(next);
  }, []);

  const lines = useMemo(
    () => (logWindow ? windowLines(logWindow) : []),
    [logWindow],
  );
  const getItemKey = useCallback(
    (index: number) => lines[index]?.offset ?? index,
    [lines],
  );
  const estimateSize = useCallback(
    (index: number) => {
      const line = lines[index];
      return line ? estimateLogRowHeight(line, widthRef.current) : 49;
    },
    [lines],
  );
  const virtualizer = useVirtualizer({
    count: lines.length,
    getScrollElement: () => scrollRef.current,
    estimateSize,
    overscan: 8,
    getItemKey,
  });
  useLayoutEffect(() => {
    const element = scrollRef.current;
    if (!element) return;
    const update = () => {
      const width = element.clientWidth;
      if (width === widthRef.current) return;
      widthRef.current = width;
      virtualizer.measure();
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, [virtualizer, scrollRef]);

  const abortLoad = useCallback(() => {
    loadGeneration.current += 1;
    loadAbort.current?.abort();
    loadAbort.current = null;
  }, []);

  const runLoad = useCallback(
    async (mode: "jump" | "older" | "newer", direction: LogDirection) => {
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
      if (mode === "jump") {
        pendingAnchor.current = null;
        scrollIntent.current = backward ? "end" : "start";
      }
      setBusy({
        direction,
        scanned:
          mode === "jump" ? (backward ? log.size : 0) : (startCursor ?? 0),
        size: log.size,
      });
      let working = existing;
      let cursor = startCursor ?? 0;
      let fromEnd = mode === "jump" && backward;
      let gathered = 0;
      const startedAt = Date.now();
      try {
        for (;;) {
          const page = await api.readLogPage(token, {
            logId: log.id,
            fromEnd,
            cursor,
            direction,
            limit: LOG_PAGE_LIMIT,
            filter,
          });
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
          setBusy({
            direction,
            scanned: page.scannedTo,
            size: page.size,
          });
          if (mode === "jump") {
            const wait = MIN_JUMP_MS - (Date.now() - startedAt);
            if (wait > 0) {
              await new Promise<void>((resolve) => {
                window.setTimeout(resolve, wait);
              });
              if (
                abort.signal.aborted ||
                generation !== loadGeneration.current
              ) {
                return;
              }
            }
          }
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
        scrollIntent.current = null;
        pendingAnchor.current = null;
        setError(handleFailure(cause));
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
      showWindow,
    ],
  );

  const loadEnd = useCallback(() => {
    void runLoad("jump", "backward");
  }, [runLoad]);

  const loadStart = useCallback(() => {
    void runLoad("jump", "forward");
  }, [runLoad]);

  const loadOlder = useCallback(() => {
    const current = windowRef.current;
    if (!current) return;
    const scroller = scrollRef.current;
    const workingLines = windowLines(current);
    const first = scroller
      ? virtualizer.getVirtualItemForOffset(scroller.scrollTop)
      : undefined;
    const line = first ? workingLines[first.index] : undefined;
    if (scroller && first && line) {
      pendingAnchor.current = {
        offset: line.offset,
        viewportOffset: first.start - scroller.scrollTop,
      };
    }
    void runLoad("older", "backward");
  }, [runLoad, virtualizer, scrollRef]);

  const loadNewer = useCallback(() => {
    void runLoad("newer", "forward");
  }, [runLoad]);

  const loadOlderAtTop = useCallback(() => {
    if (
      settling.current ||
      loadAbort.current !== null ||
      touchGesture.current !== null
    ) {
      return;
    }
    const scroller = scrollRef.current;
    const current = windowRef.current;
    if (!scroller || !current || olderCursor(current) === null) return;
    if (scroller.scrollTop > OLDER_LOAD_THRESHOLD) return;
    loadOlder();
  }, [loadOlder, scrollRef, touchGesture]);

  function stopLoad() {
    abortLoad();
    setBusy(null);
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
    if (busy || lines.length === 0) return;
    const intent = scrollIntent.current;
    if (!intent) return;
    scrollIntent.current = null;
    const scroller = scrollRef.current;
    if (!scroller) return;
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
      if (pendingAnchor.current) return;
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
      }
    };
    step();
    return () => {
      cancelAnimationFrame(frame);
      settling.current = false;
    };
  }, [lines, busy, scrollRef]);

  useLayoutEffect(() => {
    const anchor = pendingAnchor.current;
    if (!anchor) return;
    const scroller = scrollRef.current;
    if (!scroller) return;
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
      const index = lines.findIndex((line) => line.offset === anchor.offset);
      if (index < 0) {
        settling.current = false;
        return;
      }
      const placement = virtualizer.getOffsetForIndex(index, "start");
      if (!placement) {
        settling.current = false;
        return;
      }
      const total = virtualizer.getTotalSize();
      const max = Math.max(total - element.clientHeight, 0);
      const target = Math.min(
        Math.max(anchorScrollTop(placement[0], anchor.viewportOffset), 0),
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
        if (busy === null) pendingAnchor.current = null;
      }
    };
    step();
    return () => {
      cancelAnimationFrame(frame);
      settling.current = false;
    };
  }, [lines, virtualizer, busy, scrollRef, touchGesture]);

  return {
    lines,
    virtualizer,
    busy,
    error,
    snapshot,
    older: logWindow ? olderCursor(logWindow) : null,
    newer: logWindow ? newerCursor(logWindow) : null,
    loadEnd,
    loadStart,
    loadOlder,
    loadNewer,
    loadOlderAtTop,
    stopLoad,
  };
}
