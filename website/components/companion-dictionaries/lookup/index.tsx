"use client";

import { cn } from "@cloudflare/kumo";
import { Badge } from "@cloudflare/kumo/components/badge";
import { Banner } from "@cloudflare/kumo/components/banner";
import { Button } from "@cloudflare/kumo/components/button";
import { Collapsible } from "@cloudflare/kumo/components/collapsible";
import { Empty } from "@cloudflare/kumo/components/empty";
import { Input } from "@cloudflare/kumo/components/input";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Select } from "@cloudflare/kumo/components/select";
import {
  ArrowLeftIcon,
  ArrowRightIcon,
  BookOpenIcon,
  CaretDownIcon,
  CaretRightIcon,
  MagnifyingGlassIcon,
  WarningCircleIcon,
} from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  classifyCompanionFailure,
  type InstalledDictionary,
} from "@/lib/companion";
import type {
  DictionaryEntry,
  LookUpResponse,
  LookupProblem,
} from "@/lib/companion-dictionary-lookup";
import { formatCount, installedName } from "@/lib/companion-dictionaries";
import { ScrollArea } from "@/components/scroll-area";
import type { CompanionDictionariesApi } from "../api";
import {
  DefinitionBody,
  hasTextSelection,
  type PreviewAnchor,
  type PreviewRequest,
} from "./definition";
import { LookUpCache, lookUpCacheSignature } from "./cache";
import { buildPreviewResult, PreviewCard } from "./preview";

const COMPACT_WIDTH = 768;
const PREVIEW_OPEN_DELAY_MS = 300;
const PREVIEW_CLOSE_DELAY_MS = 160;
const SUGGEST_DELAY_MS = 120;
const MAX_LOOKUP_CACHE = 200;

type DictionaryStatus = "ready" | "indexing" | "failed";

type DictionaryTableRow = {
  dictionary: InstalledDictionary;
  entries: DictionaryEntry[];
  problem: LookupProblem;
  truncated: boolean;
  status: DictionaryStatus;
};

type PreviewState = {
  request: PreviewRequest;
  response: LookUpResponse | null;
  loading: boolean;
  failed: boolean;
};

/**
 * Outcome of looking the word up in one dictionary, for an answer in `results`
 * that left entries of that dictionary out.
 */
type SingleLookupState = {
  results: LookUpResponse;
  dictionaryId: string;
  /** `null` when the request failed. */
  response: LookUpResponse | null;
  error: string | null;
};

export type DictionariesLookupProps = {
  token: string;
  dictionaries: InstalledDictionary[];
  api: Pick<CompanionDictionariesApi, "lookUp" | "suggest">;
  onBrowseAvailable: () => void;
  onTokenRejected?: () => void;
  initialQuery?: string;
  initialWord?: string | null;
  initialDictionaryId?: string;
  initialTrail?: string[];
  initialTrailIndex?: number;
};

function isAbortError(error: unknown): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "name" in error &&
    error.name === "AbortError"
  );
}

function EntryView({
  entry,
  onLookup,
  onWordHover,
  onWordLeave,
  onWordClick,
  onPreviewDismiss,
  previewWord,
  originDictionaryId,
  expanded,
  onToggle,
}: {
  entry: DictionaryEntry;
  onLookup: (word: string) => void;
  onWordHover: (
    word: string,
    anchor: PreviewAnchor,
    originDictionaryId: string,
  ) => void;
  onWordLeave: () => void;
  onWordClick: (request: PreviewRequest) => void;
  onPreviewDismiss: () => void;
  previewWord: string | null;
  originDictionaryId: string;
  expanded: boolean;
  onToggle: () => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const long = entry.body.length > 520 || entry.body.split("\n").length > 10;
  return (
    <article className="grid gap-2">
      <header className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <h3 className="text-base font-semibold text-kumo-default">
          {entry.headword}
        </h3>
      </header>
      <div
        className={cn(
          "min-w-0",
          long && !expanded ? "max-h-56 overflow-hidden" : undefined,
        )}
      >
        <DefinitionBody
          body={entry.body}
          onLookup={onLookup}
          onPreviewDismiss={onPreviewDismiss}
          onWordClick={onWordClick}
          onWordHover={onWordHover}
          onWordLeave={onWordLeave}
          originDictionaryId={originDictionaryId}
          previewWord={previewWord}
        />
      </div>
      {long ? (
        <Button
          aria-expanded={expanded}
          className="w-fit"
          onClick={onToggle}
          size="sm"
          variant="ghost"
        >
          {expanded ? t("lookup.showLess") : t("lookup.showMore")}
        </Button>
      ) : null}
    </article>
  );
}

function DictionaryRow({
  name,
  detail,
  count,
  truncated = false,
  status,
  active,
  onClick,
}: {
  name: string;
  detail: string;
  count: number;
  truncated?: boolean;
  status?: DictionaryStatus;
  active: boolean;
  onClick: () => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  return (
    <button
      aria-pressed={active}
      className={cn(
        "grid w-full cursor-pointer gap-0.5 rounded-md px-2 py-1.5 text-left focus-visible:ring-2 focus-visible:ring-kumo-focus focus-visible:outline-none",
        active ? "bg-kumo-tint" : "hover:bg-kumo-tint",
      )}
      onClick={onClick}
      type="button"
    >
      <span className="flex items-center justify-between gap-2">
        <span className="min-w-0 truncate text-sm font-medium text-kumo-default">
          {name}
        </span>
        <span className="flex shrink-0 items-center gap-1.5">
          {status === "indexing" ? (
            <Loader aria-label={t("lookup.indexingAria")} size={12} />
          ) : null}
          {status === "failed" ? (
            <WarningCircleIcon
              aria-hidden="true"
              className="text-kumo-danger"
              size={14}
            />
          ) : null}
          <span className="text-xs text-kumo-subtle tabular-nums">
            {formatCount(count, locale)}
            {truncated ? "+" : ""}
          </span>
        </span>
      </span>
      <span className="truncate text-xs text-kumo-subtle">{detail}</span>
    </button>
  );
}

export function DictionariesLookup({
  token,
  dictionaries,
  api,
  onBrowseAvailable,
  onTokenRejected,
  initialQuery = "",
  initialWord = null,
  initialDictionaryId = "all",
  initialTrail,
  initialTrailIndex,
}: DictionariesLookupProps) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const universal = t("universal");
  const suggestionsId = useId();
  const rootRef = useRef<HTMLDivElement>(null);
  const cacheRef = useRef(new LookUpCache(MAX_LOOKUP_CACHE));
  const openTimerRef = useRef<number | null>(null);
  const closeTimerRef = useRef<number | null>(null);
  const previewAbortRef = useRef<AbortController | null>(null);
  const previewSeqRef = useRef(0);
  const suggestSeqRef = useRef(0);
  const [width, setWidth] = useState(1280);
  const [query, setQuery] = useState(initialQuery);
  const [word, setWord] = useState<string | null>(initialWord);
  const [dictionaryId, setDictionaryId] = useState(initialDictionaryId);
  const [results, setResults] = useState<LookUpResponse | null>(null);
  const [singleLookup, setSingleLookup] = useState<SingleLookupState | null>(
    null,
  );
  const [loading, setLoading] = useState(initialWord !== null);
  const [error, setError] = useState<string | null>(null);
  const [lookupAttempt, setLookupAttempt] = useState(0);
  const [singleAttempt, setSingleAttempt] = useState(0);
  const [suggestions, setSuggestions] = useState<string[]>([]);
  const [suggestionsOpen, setSuggestionsOpen] = useState(false);
  const [activeSuggestionIndex, setActiveSuggestion] = useState<number | null>(
    null,
  );
  const [expandedEntries, setExpandedEntries] = useState<
    Record<string, boolean>
  >({});
  const [preview, setPreview] = useState<PreviewState | null>(null);
  const [trail, setTrail] = useState<string[]>(
    () => initialTrail ?? (initialWord ? [initialWord] : []),
  );
  const [trailIndex, setTrailIndex] = useState(() => {
    const words = initialTrail ?? (initialWord ? [initialWord] : []);
    if (words.length === 0) return -1;
    return Math.min(
      Math.max(initialTrailIndex ?? words.length - 1, 0),
      words.length - 1,
    );
  });

  const hasDictionaries = dictionaries.length > 0;
  const dictionarySignature = useMemo(
    () => lookUpCacheSignature(dictionaries),
    [dictionaries],
  );
  const selectedDictionaryId =
    dictionaryId !== "all" &&
    dictionaries.some((dictionary) => dictionary.id === dictionaryId)
      ? dictionaryId
      : "all";

  const handleLookupFailure = useCallback(
    (failure: unknown): string => {
      const classified = classifyCompanionFailure(failure);
      if (classified.kind === "unauthorized") {
        onTokenRejected?.();
        return "";
      }
      return classified.message;
    },
    [onTokenRejected],
  );

  function changeWord(next: string) {
    setWord(next);
    setError(null);
    const cache = cacheRef.current;
    cache.sync(dictionarySignature);
    if (!next) {
      setResults(null);
      setLoading(false);
      return;
    }
    const cached = cache.get(next);
    if (cached) {
      setResults(cached);
      setLoading(false);
      return;
    }
    setResults(null);
    setLoading(true);
    setLookupAttempt((value) => value + 1);
  }

  useEffect(() => {
    const element = rootRef.current;
    if (!element) return;
    const update = () => setWidth(element.getBoundingClientRect().width);
    update();
    if (typeof ResizeObserver === "undefined") {
      window.addEventListener("resize", update);
      return () => window.removeEventListener("resize", update);
    }
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const cache = cacheRef.current;
    cache.sync(dictionarySignature);
    if (!word || !hasDictionaries) return;
    if (cache.get(word)) return;
    let active = true;
    const controller = new AbortController();
    api.lookUp(token, word.trim(), "", controller.signal).then(
      (response) => {
        if (!active || controller.signal.aborted) return;
        cache.set(dictionarySignature, word, response);
        setError(null);
        setResults(response);
        setLoading(false);
      },
      (failure: unknown) => {
        if (!active || controller.signal.aborted || isAbortError(failure)) {
          return;
        }
        const message = handleLookupFailure(failure);
        setError(message || null);
        setLoading(false);
      },
    );
    return () => {
      active = false;
      controller.abort();
    };
  }, [
    word,
    hasDictionaries,
    dictionarySignature,
    token,
    api,
    handleLookupFailure,
    lookupAttempt,
  ]);

  useEffect(() => {
    if (!results || !word || selectedDictionaryId === "all") return;
    const match = results.dictionaries.find(
      (candidate) => candidate.dictionary === selectedDictionaryId,
    );
    if (!match?.truncated) return;
    let active = true;
    const controller = new AbortController();
    api.lookUp(token, word, selectedDictionaryId, controller.signal).then(
      (response) => {
        if (!active || controller.signal.aborted) return;
        setSingleLookup({
          results,
          dictionaryId: selectedDictionaryId,
          response,
          error: null,
        });
      },
      (failure: unknown) => {
        if (!active || controller.signal.aborted || isAbortError(failure)) {
          return;
        }
        const message = handleLookupFailure(failure);
        setSingleLookup({
          results,
          dictionaryId: selectedDictionaryId,
          response: null,
          error: message || null,
        });
      },
    );
    return () => {
      active = false;
      controller.abort();
    };
  }, [
    results,
    word,
    selectedDictionaryId,
    token,
    api,
    handleLookupFailure,
    singleAttempt,
  ]);

  useEffect(() => {
    const prefix = query.trim();
    if (!suggestionsOpen || !prefix) {
      suggestSeqRef.current += 1;
      return;
    }
    const seq = ++suggestSeqRef.current;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      if (seq !== suggestSeqRef.current || controller.signal.aborted) return;
      api
        .suggest(
          token,
          prefix,
          selectedDictionaryId === "all" ? "" : selectedDictionaryId,
          controller.signal,
        )
        .then(
          (words) => {
            if (seq !== suggestSeqRef.current || controller.signal.aborted) {
              return;
            }
            setSuggestions(words.slice(0, 8));
            setActiveSuggestion(null);
          },
          (failure: unknown) => {
            if (
              seq !== suggestSeqRef.current ||
              controller.signal.aborted ||
              isAbortError(failure)
            ) {
              return;
            }
            handleLookupFailure(failure);
            setSuggestions([]);
            setActiveSuggestion(null);
          },
        );
    }, SUGGEST_DELAY_MS);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [
    query,
    suggestionsOpen,
    selectedDictionaryId,
    token,
    api,
    handleLookupFailure,
  ]);

  useEffect(() => {
    return () => {
      if (openTimerRef.current !== null) {
        window.clearTimeout(openTimerRef.current);
      }
      if (closeTimerRef.current !== null) {
        window.clearTimeout(closeTimerRef.current);
      }
      previewAbortRef.current?.abort();
    };
  }, []);

  const previewOpen = preview !== null;
  useEffect(() => {
    if (!previewOpen) return;
    const close = () => {
      if (openTimerRef.current !== null) {
        window.clearTimeout(openTimerRef.current);
        openTimerRef.current = null;
      }
      if (closeTimerRef.current !== null) {
        window.clearTimeout(closeTimerRef.current);
        closeTimerRef.current = null;
      }
      previewSeqRef.current += 1;
      previewAbortRef.current?.abort();
      previewAbortRef.current = null;
      setPreview(null);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      close();
    };
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("scroll", close, true);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("scroll", close, true);
    };
  }, [previewOpen]);

  function dismissPreview() {
    if (openTimerRef.current !== null) {
      window.clearTimeout(openTimerRef.current);
      openTimerRef.current = null;
    }
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
    previewSeqRef.current += 1;
    previewAbortRef.current?.abort();
    previewAbortRef.current = null;
    setPreview(null);
  }

  function cancelPreviewClose() {
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
  }

  function schedulePreviewClose() {
    if (openTimerRef.current !== null) {
      window.clearTimeout(openTimerRef.current);
      openTimerRef.current = null;
    }
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current);
    }
    closeTimerRef.current = window.setTimeout(() => {
      closeTimerRef.current = null;
      previewSeqRef.current += 1;
      previewAbortRef.current?.abort();
      previewAbortRef.current = null;
      setPreview(null);
    }, PREVIEW_CLOSE_DELAY_MS);
  }

  function showPreview(request: PreviewRequest) {
    if (openTimerRef.current !== null) {
      window.clearTimeout(openTimerRef.current);
      openTimerRef.current = null;
    }
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
    previewAbortRef.current?.abort();
    previewAbortRef.current = null;
    const seq = ++previewSeqRef.current;
    const cache = cacheRef.current;
    cache.sync(dictionarySignature);
    const cached = cache.get(request.word);
    if (cached) {
      setPreview({ request, response: cached, loading: false, failed: false });
      return;
    }
    setPreview({ request, response: null, loading: true, failed: false });
    const controller = new AbortController();
    previewAbortRef.current = controller;
    api.lookUp(token, request.word.trim(), "", controller.signal).then(
      (response) => {
        if (seq !== previewSeqRef.current || controller.signal.aborted) {
          return;
        }
        cache.set(dictionarySignature, request.word, response);
        setPreview((current) =>
          current?.request === request
            ? { request, response, loading: false, failed: false }
            : current,
        );
      },
      (failure: unknown) => {
        if (
          seq !== previewSeqRef.current ||
          controller.signal.aborted ||
          isAbortError(failure)
        ) {
          return;
        }
        handleLookupFailure(failure);
        setPreview((current) =>
          current?.request === request
            ? { ...current, loading: false, failed: true }
            : current,
        );
      },
    );
  }

  function handleWordHover(
    hoveredWord: string,
    anchor: PreviewAnchor,
    originDictionaryId: string,
  ) {
    if (openTimerRef.current !== null) {
      window.clearTimeout(openTimerRef.current);
      openTimerRef.current = null;
    }
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current);
      closeTimerRef.current = null;
    }
    openTimerRef.current = window.setTimeout(() => {
      openTimerRef.current = null;
      if (hasTextSelection()) return;
      showPreview({
        word: hoveredWord,
        originDictionaryId,
        anchor,
        source: "mouse",
      });
    }, PREVIEW_OPEN_DELAY_MS);
  }

  const compact = width < COMPACT_WIDTH;

  function handleWordClick(request: PreviewRequest) {
    if (request.source === "mouse" && !compact) {
      dismissPreview();
      followLink(request.word);
      return;
    }
    if (
      request.source === "keyboard" &&
      preview?.request.word.toLowerCase() === request.word.toLowerCase()
    ) {
      dismissPreview();
      followLink(request.word);
      return;
    }
    showPreview(request);
  }

  function runSearch(raw: string) {
    const trimmed = raw.trim();
    closeSuggestions();
    if (!trimmed) {
      setQuery("");
      setTrail([]);
      setTrailIndex(-1);
      changeWord("");
      return;
    }
    setQuery(trimmed);
    changeWord(trimmed);
    setTrail([trimmed]);
    setTrailIndex(0);
  }

  function followLink(next: string) {
    const trimmed = next.trim();
    if (!trimmed) return;
    dismissPreview();
    closeSuggestions();
    setQuery(trimmed);
    const nextTrail = [...trail.slice(0, trailIndex + 1), trimmed];
    setTrail(nextTrail);
    setTrailIndex(nextTrail.length - 1);
    changeWord(trimmed);
  }

  function goToTrail(index: number) {
    const destination = trail[index];
    if (destination === undefined) return;
    dismissPreview();
    setTrailIndex(index);
    setQuery(destination);
    closeSuggestions();
    changeWord(destination);
  }

  function toggleEntry(key: string) {
    setExpandedEntries((current) => ({ ...current, [key]: !current[key] }));
  }

  function closeSuggestions() {
    suggestSeqRef.current += 1;
    setSuggestionsOpen(false);
    setSuggestions([]);
    setActiveSuggestion(null);
  }

  function selectDictionary(next: string) {
    suggestSeqRef.current += 1;
    setDictionaryId(next);
    setSuggestions([]);
    setActiveSuggestion(null);
  }

  const matchById = useMemo(
    () =>
      new Map(
        (results?.dictionaries ?? []).map((match) => [match.dictionary, match]),
      ),
    [results],
  );

  const singleLookupActive =
    selectedDictionaryId !== "all" &&
    results !== null &&
    matchById.get(selectedDictionaryId)?.truncated === true;
  const activeSingle =
    singleLookupActive &&
    singleLookup !== null &&
    singleLookup.results === results &&
    singleLookup.dictionaryId === selectedDictionaryId
      ? singleLookup
      : null;
  const singleResponse = activeSingle?.response ?? null;
  const table: DictionaryTableRow[] = dictionaries.map((dictionary) => {
    const match =
      singleResponse !== null && dictionary.id === selectedDictionaryId
        ? singleResponse.dictionaries.find(
            (candidate) => candidate.dictionary === dictionary.id,
          )
        : matchById.get(dictionary.id);
    const problem = match?.problem ?? "unspecified";
    const status: DictionaryStatus =
      problem === "unreadable"
        ? "failed"
        : problem === "indexing"
          ? "indexing"
          : dictionary.indexing
            ? "indexing"
            : "ready";
    return {
      dictionary,
      entries: match?.entries ?? [],
      problem,
      truncated: match?.truncated ?? false,
      status,
    };
  });

  const selectedTable = table.filter(
    (row) =>
      selectedDictionaryId === "all" ||
      row.dictionary.id === selectedDictionaryId,
  );
  const groups = selectedTable.filter((row) => row.entries.length > 0);
  const totalMatches = table.reduce((sum, row) => sum + row.entries.length, 0);
  const totalTruncated = table.some((row) => row.truncated);
  const indexingRows = selectedTable.filter((row) => row.status === "indexing");
  const failedRows = selectedTable.filter((row) => row.status === "failed");
  const truncatedRows = selectedTable.filter((row) => row.truncated);
  const singleLoading = singleLookupActive && activeSingle === null;
  const singleFailed = activeSingle !== null && singleResponse === null;
  const shownError = singleFailed ? (activeSingle?.error ?? null) : error;
  const activeSuggestion =
    activeSuggestionIndex === null
      ? null
      : Math.min(activeSuggestionIndex, Math.max(0, suggestions.length - 1));
  const showSuggestions = suggestionsOpen && suggestions.length > 0;
  const previewResult = useMemo(
    () =>
      preview
        ? buildPreviewResult(
            preview.request,
            preview.response,
            preview.loading,
            preview.failed,
            dictionaries,
            locale,
            universal,
          )
        : null,
    [preview, dictionaries, locale, universal],
  );

  const notices =
    indexingRows.length === 0 &&
    failedRows.length === 0 &&
    truncatedRows.length === 0 ? null : (
      <div className="grid gap-2">
        {indexingRows.length > 0 ? (
          <Banner
            description={t("lookup.indexingDescription")}
            size="sm"
            title={t("lookup.indexingTitle", {
              names: indexingRows
                .map((row) => installedName(row.dictionary, locale, universal))
                .join(", "),
            })}
            variant="alert"
          />
        ) : null}
        {failedRows.length > 0 ? (
          <Banner
            description={t("lookup.unreadableDescription")}
            size="sm"
            title={t("lookup.unreadableTitle", {
              names: failedRows
                .map((row) => installedName(row.dictionary, locale, universal))
                .join(", "),
            })}
            variant="error"
          />
        ) : null}
        {truncatedRows.length > 0 ? (
          <Banner
            description={
              selectedDictionaryId === "all"
                ? t("lookup.truncatedDescription")
                : t("lookup.truncatedAloneDescription")
            }
            size="sm"
            title={t("lookup.truncatedTitle", {
              names: truncatedRows
                .map((row) => installedName(row.dictionary, locale, universal))
                .join(", "),
            })}
            variant="alert"
          />
        ) : null}
      </div>
    );

  function sourceLabel(dictionary: InstalledDictionary): string {
    return t(`sources.${dictionary.source}`);
  }

  function statusLabel(status: DictionaryStatus): string {
    if (status === "indexing") return t("lookup.statusIndexing");
    if (status === "failed") return t("lookup.statusFailed");
    return t("lookup.statusReady");
  }

  const dictionaryList = (children: ReactNode) => (
    <aside
      aria-label={t("lookup.dictionariesHeading")}
      className="w-64 shrink-0 rounded-lg bg-kumo-base p-2 ring ring-kumo-line"
    >
      <h2 className="px-2 py-1 text-xs font-medium text-kumo-subtle">
        {t("lookup.dictionariesHeading")}
      </h2>
      <ScrollArea
        className="max-h-96"
        contentClassName="grid gap-0.5"
        edge="inside"
      >
        {children}
      </ScrollArea>
    </aside>
  );

  const dictionaryRows = (
    <>
      <DictionaryRow
        active={selectedDictionaryId === "all"}
        count={totalMatches}
        detail={t("lookup.installedCount", { count: dictionaries.length })}
        name={t("lookup.allDictionaries")}
        onClick={() => selectDictionary("all")}
        truncated={totalTruncated}
      />
      {dictionaries.map((dictionary) => {
        const row = table.find(
          (candidate) => candidate.dictionary.id === dictionary.id,
        );
        const status = row?.status ?? "ready";
        return (
          <DictionaryRow
            active={selectedDictionaryId === dictionary.id}
            count={row?.entries.length ?? 0}
            detail={`${sourceLabel(dictionary)} · ${statusLabel(status)}`}
            truncated={row?.truncated ?? false}
            key={dictionary.id}
            name={installedName(dictionary, locale, universal)}
            onClick={() =>
              selectDictionary(
                selectedDictionaryId === dictionary.id ? "all" : dictionary.id,
              )
            }
            status={status}
          />
        );
      })}
    </>
  );

  function dictionarySelect(className: string) {
    return (
      <Select
        aria-label={t("lookup.dictionaryLabel")}
        className={className}
        onValueChange={(next) => {
          if (typeof next === "string") selectDictionary(next);
        }}
        renderValue={(value) => {
          if (value === "all") return t("lookup.allDictionaries");
          const dictionary = dictionaries.find((item) => item.id === value);
          return dictionary
            ? installedName(dictionary, locale, universal)
            : String(value);
        }}
        value={selectedDictionaryId}
      >
        <Select.Option value="all">{t("lookup.allDictionaries")}</Select.Option>
        {dictionaries.map((dictionary) => (
          <Select.Option key={dictionary.id} value={dictionary.id}>
            {installedName(dictionary, locale, universal)}
          </Select.Option>
        ))}
      </Select>
    );
  }

  function entryFor(
    entry: DictionaryEntry,
    row: DictionaryTableRow,
    index: number,
  ) {
    const key = `${row.dictionary.id}:${entry.headword}:${index}`;
    return (
      <EntryView
        entry={entry}
        expanded={expandedEntries[key] === true}
        key={key}
        onLookup={followLink}
        onPreviewDismiss={dismissPreview}
        onToggle={() => toggleEntry(key)}
        onWordClick={handleWordClick}
        onWordHover={handleWordHover}
        onWordLeave={schedulePreviewClose}
        originDictionaryId={row.dictionary.id}
        previewWord={preview?.request.word ?? null}
      />
    );
  }

  const splitGroups = groups.map((row) => (
    <section
      className="grid gap-3 rounded-lg bg-kumo-base px-4 py-3 ring ring-kumo-line"
      key={row.dictionary.id}
    >
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold text-kumo-default">
          {installedName(row.dictionary, locale, universal)}
        </h2>
        <Badge variant="outline">{sourceLabel(row.dictionary)}</Badge>
        <span className="text-xs text-kumo-subtle">
          {t("lookup.matchCount", { count: row.entries.length })}
        </span>
      </div>
      {row.entries.map((entry, index) => entryFor(entry, row, index))}
    </section>
  ));

  const stackedSections = groups.map((row) => (
    <Collapsible.Root
      className="overflow-hidden rounded-lg bg-kumo-base ring ring-kumo-line"
      defaultOpen
      key={row.dictionary.id}
    >
      <Collapsible.Trigger className="flex w-full cursor-pointer items-center justify-between gap-3 px-4 py-3 text-left hover:bg-kumo-tint focus-visible:ring-2 focus-visible:ring-kumo-focus focus-visible:outline-none">
        <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <span className="flex min-w-0 items-center gap-2">
            <BookOpenIcon
              aria-hidden="true"
              className="shrink-0 text-kumo-subtle"
              size={16}
            />
            <span className="min-w-0 text-sm font-medium break-words text-kumo-default">
              {installedName(row.dictionary, locale, universal)}
            </span>
          </span>
          <Badge variant="outline">{sourceLabel(row.dictionary)}</Badge>
        </span>
        <span className="flex shrink-0 items-center gap-2 text-xs text-kumo-subtle">
          <span>{t("lookup.matchCount", { count: row.entries.length })}</span>
          <CaretDownIcon aria-hidden="true" size={16} />
        </span>
      </Collapsible.Trigger>
      <Collapsible.Panel className="border-t border-kumo-line px-4 py-3">
        <div className="grid gap-4">
          {row.entries.map((entry, index) => entryFor(entry, row, index))}
        </div>
      </Collapsible.Panel>
    </Collapsible.Root>
  ));

  let content: ReactNode;
  if (loading || singleLoading) {
    content = (
      <div
        aria-live="polite"
        className="grid justify-items-center gap-3 rounded-lg bg-kumo-base px-4 py-8 ring ring-kumo-line"
      >
        <Loader aria-label={t("lookup.loadingWord", { word: word ?? query })} />
        <p className="text-sm text-kumo-subtle">
          {t("lookup.loadingWord", { word: word ?? query })}
        </p>
      </div>
    );
  } else if (singleFailed || error !== null) {
    content = (
      <div className="grid gap-3 rounded-lg bg-kumo-base px-4 py-6 ring ring-kumo-line">
        <p className="text-sm font-medium text-kumo-default">
          {t("lookup.lookupErrorTitle")}
        </p>
        {shownError ? (
          <p className="text-sm text-kumo-subtle">{shownError}</p>
        ) : null}
        <Button
          className="w-fit"
          onClick={() => {
            if (singleFailed) {
              setSingleLookup(null);
              setSingleAttempt((value) => value + 1);
              return;
            }
            setError(null);
            setResults(null);
            setLoading(true);
            setLookupAttempt((value) => value + 1);
          }}
          size="sm"
          variant="secondary"
        >
          {t("lookup.tryAgain")}
        </Button>
      </div>
    );
  } else if (!word) {
    content = (
      <>
        {notices}
        <Empty
          description={t("lookup.initialDescription")}
          icon={<BookOpenIcon aria-hidden="true" size={32} />}
          size="sm"
          title={t("lookup.initialTitle")}
        />
      </>
    );
  } else if (groups.length === 0) {
    const similar = results?.similar ?? [];
    content = (
      <>
        {notices}
        <div className="grid gap-3 rounded-lg bg-kumo-base px-4 py-6 ring ring-kumo-line">
          <div className="grid gap-1">
            <h2 className="text-base font-semibold text-kumo-default">
              {t("lookup.noMatchTitle", { word })}
            </h2>
            <p className="text-sm text-kumo-subtle">
              {t("lookup.noMatchDescription")}
            </p>
          </div>
          {similar.length > 0 ? (
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-xs text-kumo-subtle">
                {t("lookup.nearSpellings")}
              </span>
              {similar.map((spelling) => (
                <Button
                  key={spelling}
                  onClick={() => runSearch(spelling)}
                  size="sm"
                  variant="secondary"
                >
                  {spelling}
                </Button>
              ))}
            </div>
          ) : (
            <p className="text-sm text-kumo-subtle">
              {t("lookup.noNearSpellings")}
            </p>
          )}
        </div>
      </>
    );
  } else if (compact) {
    content = (
      <div className="grid gap-3">
        {notices}
        {stackedSections}
      </div>
    );
  } else {
    content = (
      <div className="flex items-start gap-4">
        {dictionaryList(dictionaryRows)}
        <div className="grid min-w-0 flex-1 gap-3">
          {notices}
          {splitGroups}
        </div>
      </div>
    );
  }

  const emptyState = (
    <Empty
      contents={
        <Button onClick={onBrowseAvailable} variant="primary">
          {t("lookup.browseAvailable")}
        </Button>
      }
      description={t("lookup.emptyDescription")}
      icon={<BookOpenIcon aria-hidden="true" size={32} />}
      size="sm"
      title={t("lookup.emptyTitle")}
    />
  );

  return (
    <div className="grid gap-4 text-sm text-kumo-default" ref={rootRef}>
      {dictionaries.length === 0 ? (
        emptyState
      ) : (
        <>
          <form
            className={cn(
              "gap-2",
              compact
                ? "grid grid-cols-[minmax(0,1fr)_auto]"
                : "flex items-center",
            )}
            onSubmit={(event) => {
              event.preventDefault();
              runSearch(query);
            }}
          >
            <div
              className={cn("relative min-w-0", compact ? undefined : "flex-1")}
            >
              <MagnifyingGlassIcon
                aria-hidden="true"
                className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-kumo-subtle"
                size={16}
              />
              <Input
                aria-activedescendant={
                  showSuggestions && activeSuggestion !== null
                    ? `${suggestionsId}-option-${activeSuggestion}`
                    : undefined
                }
                aria-autocomplete="list"
                aria-controls={suggestionsId}
                aria-expanded={showSuggestions}
                aria-label={t("lookup.searchLabel")}
                className="w-full pl-9"
                onBlur={() => closeSuggestions()}
                onChange={(event) => {
                  suggestSeqRef.current += 1;
                  setSuggestions([]);
                  setActiveSuggestion(null);
                  setQuery(event.target.value);
                  setSuggestionsOpen(true);
                }}
                onKeyDown={(event) => {
                  if (event.key === "Escape") {
                    if (suggestionsOpen) {
                      event.preventDefault();
                      closeSuggestions();
                    }
                    return;
                  }
                  if (suggestions.length === 0) return;
                  if (event.key === "ArrowDown") {
                    event.preventDefault();
                    if (!suggestionsOpen) {
                      setSuggestionsOpen(true);
                      setActiveSuggestion(0);
                    } else {
                      setActiveSuggestion((current) =>
                        current === null
                          ? 0
                          : (current + 1) % suggestions.length,
                      );
                    }
                  } else if (event.key === "ArrowUp") {
                    event.preventDefault();
                    if (!suggestionsOpen) {
                      setSuggestionsOpen(true);
                      setActiveSuggestion(suggestions.length - 1);
                    } else {
                      setActiveSuggestion((current) =>
                        current === null
                          ? suggestions.length - 1
                          : (current - 1 + suggestions.length) %
                            suggestions.length,
                      );
                    }
                  } else if (
                    event.key === "Enter" &&
                    suggestionsOpen &&
                    activeSuggestion !== null
                  ) {
                    event.preventDefault();
                    const candidate = suggestions[activeSuggestion];
                    if (candidate) runSearch(candidate);
                  }
                }}
                placeholder={t("lookup.searchPlaceholder")}
                role="combobox"
                value={query}
              />
              {showSuggestions ? (
                <div
                  aria-label={t("lookup.suggestionsLabel")}
                  className="absolute top-full right-0 left-0 z-20 mt-1 grid gap-0.5 rounded-lg bg-kumo-base p-1 ring ring-kumo-line"
                  id={suggestionsId}
                  role="listbox"
                >
                  {suggestions.map((candidate, index) => (
                    <button
                      aria-selected={index === activeSuggestion}
                      className={cn(
                        "flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm text-kumo-default",
                        index === activeSuggestion
                          ? "bg-kumo-tint"
                          : "hover:bg-kumo-tint",
                      )}
                      id={`${suggestionsId}-option-${index}`}
                      key={candidate}
                      onClick={() => runSearch(candidate)}
                      onMouseDown={(event) => event.preventDefault()}
                      role="option"
                      type="button"
                    >
                      <MagnifyingGlassIcon
                        aria-hidden="true"
                        className="text-kumo-subtle"
                        size={14}
                      />
                      <span className="truncate">{candidate}</span>
                    </button>
                  ))}
                </div>
              ) : null}
            </div>
            {compact ? (
              <>
                <Button
                  aria-label={t("lookup.lookUp")}
                  icon={MagnifyingGlassIcon}
                  shape="square"
                  type="submit"
                  variant="primary"
                />
                <div className="col-span-2">{dictionarySelect("w-full")}</div>
              </>
            ) : (
              <>
                <Button
                  icon={MagnifyingGlassIcon}
                  type="submit"
                  variant="primary"
                >
                  {t("lookup.lookUp")}
                </Button>
                {dictionarySelect("w-56")}
              </>
            )}
          </form>
          {trail.length > 0 ? (
            <nav
              aria-label={t("lookup.historyLabel")}
              className="flex min-w-0 flex-wrap items-center gap-1"
            >
              <Button
                aria-label={t("lookup.back")}
                disabled={trailIndex <= 0}
                icon={ArrowLeftIcon}
                onClick={() => goToTrail(trailIndex - 1)}
                shape="square"
                size="sm"
                variant="ghost"
              />
              <Button
                aria-label={t("lookup.forward")}
                disabled={trailIndex < 0 || trailIndex >= trail.length - 1}
                icon={ArrowRightIcon}
                onClick={() => goToTrail(trailIndex + 1)}
                shape="square"
                size="sm"
                variant="ghost"
              />
              <ol className="flex min-w-0 flex-wrap items-center gap-1">
                {trail.map((item, index) => (
                  <li
                    className="flex shrink-0 items-center gap-1"
                    key={`${item}-${index}`}
                  >
                    {index > 0 ? (
                      <CaretRightIcon
                        aria-hidden="true"
                        className="text-kumo-inactive"
                        size={12}
                      />
                    ) : null}
                    {index === trailIndex ? (
                      <span
                        aria-current="page"
                        className="rounded px-1.5 py-0.5 text-sm font-medium text-kumo-default"
                      >
                        {item}
                      </span>
                    ) : (
                      <button
                        className="cursor-pointer rounded bg-transparent px-1.5 py-0.5 text-sm text-kumo-link underline underline-offset-2 hover:text-kumo-strong focus-visible:ring-2 focus-visible:ring-kumo-focus focus-visible:outline-none"
                        onClick={() => goToTrail(index)}
                        type="button"
                      >
                        {item}
                      </button>
                    )}
                  </li>
                ))}
              </ol>
            </nav>
          ) : null}
          {content}
        </>
      )}
      {preview && previewResult ? (
        <PreviewCard
          compact={compact || preview.request.source === "touch"}
          onClose={dismissPreview}
          onEnter={cancelPreviewClose}
          onLeave={schedulePreviewClose}
          onOpen={() => {
            const target = previewResult.found
              ? previewResult.resolvedWord
              : preview.request.word;
            dismissPreview();
            followLink(target);
          }}
          onSearch={() => {
            dismissPreview();
            runSearch(preview.request.word);
          }}
          onSearchWord={(word) => {
            dismissPreview();
            runSearch(word);
          }}
          request={preview.request}
          result={previewResult}
        />
      ) : null}
    </div>
  );
}
