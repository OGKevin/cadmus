"use client";

import {
  type RefObject,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { LogDirection, LogFile, LogFilter } from "@/lib/companion";
import {
  LOG_PAGE_LIMIT,
  LOG_READ_LINES,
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
import { LOG_ROW_HEIGHT, type LogPlace } from "./use-virtual-lines";
import { useFailureMessage } from "./use-failure-message";
import type { TouchGesture } from "./use-line-selection";

/** A jump starts at an edge of the log; the others go on from the window. */
type LoadMode = "jump" | "older" | "newer";

export type LoadState = {
  mode: LoadMode;
  direction: LogDirection;
  scanned: number;
  size: number;
  /**
   * The next page loads while the user scrolls. Only the list shows it; the
   * controls around the list stay as they are.
   */
  quiet: boolean;
};

/** Distance from an end of the loaded lines, in pixels, that counts as reached. */
const EDGE_LOAD_THRESHOLD = 32;

/**
 * Distance from an end of the loaded lines, in pixels, that loads the next
 * page ahead of the reader.
 */
const BUFFER_HEIGHT = 1000 * LOG_ROW_HEIGHT;

/**
 * The same distance, in screens, while the filter matches too few lines for
 * one read to fill a page. Loading ahead would scan much of the log unasked.
 */
const SPARSE_SCREENS = 2;

/** Time without scrolling, in milliseconds, that counts as standing still. */
const REST_MS = 150;

/**
 * Waits until the reader stands still or comes near the first loaded line.
 * Lines added above move the scroll position, which disturbs a scroll that is
 * still running.
 */
async function waitForRest(
  scroller: HTMLElement | null,
  scrolledAt: RefObject<number>,
  signal: AbortSignal,
) {
  while (
    scroller &&
    !signal.aborted &&
    performance.now() - scrolledAt.current < REST_MS &&
    scroller.scrollTop > 2 * scroller.clientHeight
  ) {
    await new Promise((resolve) => setTimeout(resolve, REST_MS / 3));
  }
}

/** The loaded window of a log and the paging that fills it. */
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
  /** The loaded lines, which count only for the filter they were read with. */
  const [loaded, setLoaded] = useState<{
    filter: LogFilter;
    window: LogWindow;
  } | null>(null);
  const logWindow = loaded?.filter === filter ? loaded.window : null;
  const [busy, setBusy] = useState<LoadState | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** When the end of the log was last read. */
  const [snapshot, setSnapshot] = useState<string | null>(null);
  /** The load that Stop or an error ended early, as Continue resumes it. */
  const [interrupted, setInterrupted] = useState<Pick<
    LoadState,
    "mode" | "direction"
  > | null>(null);
  const windowRef = useRef<LogWindow | null>(null);
  const loadGeneration = useRef(0);
  const loadAbort = useRef<AbortController | null>(null);
  /** The end of the log a jump still has to scroll to, once it has lines. */
  const jumpTarget = useRef<"end" | "start" | null>("end");
  const lastScrollTop = useRef(0);
  const scrolledAt = useRef(0);
  /** The last read ran out of budget before it filled its page. */
  const sparse = useRef(false);
  const place = useMemo<LogPlace>(() => ({ jumpTarget, lastScrollTop }), []);

  const showWindow = useCallback(
    (next: LogWindow) => {
      windowRef.current = next;
      setLoaded({ filter, window: next });
    },
    [filter],
  );

  const lines = useMemo(
    () => (logWindow ? windowLines(logWindow) : []),
    [logWindow],
  );
  const hasOlder = logWindow !== null && olderCursor(logWindow) !== null;
  const hasNewer = logWindow !== null && newerCursor(logWindow) !== null;
  /** A log that is still written grows after it was listed. */
  const size = Math.max(
    log.size,
    ...(logWindow?.pages.map((entry) => entry.page.size) ?? []),
  );

  const abortLoad = useCallback(() => {
    loadGeneration.current += 1;
    loadAbort.current?.abort();
    loadAbort.current = null;
  }, []);

  const runLoad = useCallback(
    async (mode: LoadMode, direction: LogDirection, quiet = false) => {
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
        jumpTarget.current = backward ? "end" : "start";
      } else if (existing?.pages.some((entry) => entry.page.lines.length > 0)) {
        jumpTarget.current = null;
      }
      let resumeMode = mode;
      setBusy({
        mode: resumeMode,
        direction,
        scanned:
          mode === "jump" ? (backward ? log.size : 0) : (startCursor ?? 0),
        size: log.size,
        quiet,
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
              limit: LOG_READ_LINES,
              filter,
            },
            abort.signal,
          );
          if (quiet && backward) {
            await waitForRest(scrollRef.current, scrolledAt, abort.signal);
          }
          if (abort.signal.aborted || generation !== loadGeneration.current) {
            return;
          }
          if (fromEnd || !backward) {
            setSnapshot(formatSnapshotTime(new Date()));
          }
          fromEnd = false;
          sparse.current = page.partial;
          const entry = backward ? backwardPage(page) : forwardPage(page);
          gathered += entry.page.lines.length;
          working = working
            ? backward
              ? prependPage(working, entry)
              : appendPage(working, entry)
            : startWindow(entry);
          resumeMode = backward ? "older" : "newer";
          const next = backward ? entry.olderCursor : entry.newerCursor;
          const done =
            !page.partial || gathered >= LOG_PAGE_LIMIT || next === null;
          setBusy({
            mode: resumeMode,
            direction,
            scanned: page.scannedTo,
            size: page.size,
            quiet: quiet && done,
          });
          showWindow(working);
          if (done) break;
          cursor = next;
        }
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
      showWindow,
      scrollRef,
    ],
  );

  const loadEnd = useCallback(() => {
    void runLoad("jump", "backward");
  }, [runLoad]);

  const loadStart = useCallback(() => {
    void runLoad("jump", "forward");
  }, [runLoad]);

  /**
   * Loads the next page when the user scrolls towards an end and comes near
   * it. After Stop or an error only reaching the end itself loads again.
   */
  const loadAtEdge = useCallback(() => {
    const scroller = scrollRef.current;
    if (!scroller) return;
    const above = scroller.scrollTop;
    const moved = above - lastScrollTop.current;
    lastScrollTop.current = above;
    if (moved !== 0) scrolledAt.current = performance.now();
    const current = windowRef.current;
    if (
      !current ||
      loadAbort.current !== null ||
      touchGesture.current !== null
    ) {
      return;
    }
    const reach =
      interrupted !== null
        ? EDGE_LOAD_THRESHOLD
        : sparse.current
          ? SPARSE_SCREENS * scroller.clientHeight
          : BUFFER_HEIGHT;
    const below = scroller.scrollHeight - scroller.clientHeight - above;
    if (moved < 0 && above <= reach && olderCursor(current) !== null) {
      void runLoad("older", "backward", true);
    } else if (moved > 0 && below <= reach && newerCursor(current) !== null) {
      void runLoad("newer", "forward", true);
    }
  }, [runLoad, scrollRef, touchGesture, interrupted]);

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

  return {
    lines,
    hasOlder,
    hasNewer,
    size,
    place,
    busy,
    error,
    snapshot,
    loadEnd,
    loadStart,
    loadAtEdge,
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
