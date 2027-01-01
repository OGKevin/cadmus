"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { ArrowRightIcon, XIcon } from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import { createPortal } from "react-dom";
import type { InstalledDictionary } from "@/lib/companion";
import type { LookUpResponse } from "@/lib/companion-dictionary-lookup";
import { installedName } from "@/lib/companion-dictionaries";
import { previewSensesForBody, type PreviewRequest } from "./definition";

export type PreviewResult = {
  word: string;
  resolvedWord: string;
  similar: string[];
  loading: boolean;
  failed: boolean;
  found: boolean;
  senses: string[];
  dictionaryName?: string;
  moreCount: number;
};

export function buildPreviewResult(
  request: PreviewRequest,
  response: LookUpResponse | null,
  loading: boolean,
  failed: boolean,
  dictionaries: InstalledDictionary[],
  locale: string,
  universal: string,
): PreviewResult {
  const names = new Map(
    dictionaries.map((dictionary) => [
      dictionary.id,
      installedName(dictionary, locale, universal),
    ]),
  );
  const order = new Map(
    dictionaries.map((dictionary, index) => [dictionary.id, index]),
  );
  const matches = (response?.dictionaries ?? []).flatMap((match) =>
    match.problem === "unreadable"
      ? []
      : match.entries.map((entry) => ({
          dictionaryId: match.dictionary,
          entry,
        })),
  );
  const sorted = [...matches].sort((first, second) => {
    const originFirst =
      Number(second.dictionaryId === request.originDictionaryId) -
      Number(first.dictionaryId === request.originDictionaryId);
    if (originFirst !== 0) return originFirst;
    const firstOrder = order.get(first.dictionaryId) ?? Number.MAX_SAFE_INTEGER;
    const secondOrder =
      order.get(second.dictionaryId) ?? Number.MAX_SAFE_INTEGER;
    return firstOrder - secondOrder;
  });
  const first = sorted[0];
  const dictionaryIds = new Set(sorted.map((match) => match.dictionaryId));
  for (const match of response?.dictionaries ?? []) {
    if (match.truncated && match.problem !== "unreadable") {
      dictionaryIds.add(match.dictionary);
    }
  }
  return {
    word: request.word,
    resolvedWord: first?.entry.headword ?? request.word,
    similar: response?.similar ?? [],
    loading,
    failed,
    found: first !== undefined,
    senses: first ? previewSensesForBody(first.entry.body) : [],
    dictionaryName: first
      ? (names.get(first.dictionaryId) ?? first.dictionaryId)
      : undefined,
    moreCount: Math.max(0, dictionaryIds.size - 1),
  };
}

export function PreviewCard({
  request,
  result,
  compact,
  onOpen,
  onClose,
  onSearch,
  onSearchWord,
  onEnter,
  onLeave,
}: {
  request: PreviewRequest;
  result: PreviewResult;
  compact: boolean;
  onOpen: () => void;
  onClose: () => void;
  onSearch: () => void;
  onSearchWord?: (word: string) => void;
  onEnter: () => void;
  onLeave: () => void;
}) {
  const t = useTranslations("companion.dictionaries");
  if (typeof document === "undefined" || typeof window === "undefined") {
    return null;
  }
  const width = 320;
  const viewportWidth = window.innerWidth;
  const viewportHeight = window.innerHeight;
  const left = Math.max(
    12,
    Math.min(request.anchor.left, viewportWidth - width - 12),
  );
  const gap = 8;
  const estimatedHeight = 190;
  const roomBelow = viewportHeight - request.anchor.bottom;
  const flip =
    roomBelow < estimatedHeight + gap + 12 &&
    request.anchor.top > estimatedHeight + gap + 12;
  const top = flip
    ? Math.max(12, request.anchor.top - estimatedHeight - gap)
    : Math.min(
        request.anchor.bottom + gap,
        Math.max(12, viewportHeight - estimatedHeight - 12),
      );

  function activate() {
    if (result.loading || result.failed) return;
    if (result.found) onOpen();
    else onSearch();
  }

  return createPortal(
    <div
      aria-label={t("lookup.previewLabel", { word: request.word })}
      className={
        compact
          ? "fixed inset-x-0 bottom-0 z-50 mx-auto w-full max-w-[400px] cursor-pointer rounded-t-xl bg-kumo-base p-4 ring ring-kumo-line focus-visible:ring-2 focus-visible:ring-kumo-focus focus-visible:outline-none"
          : "fixed z-50 cursor-pointer rounded-lg bg-kumo-base p-4 ring ring-kumo-line focus-visible:ring-2 focus-visible:ring-kumo-focus focus-visible:outline-none"
      }
      onClick={activate}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          onClose();
          return;
        }
        if (event.target !== event.currentTarget) return;
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          activate();
        }
      }}
      onMouseEnter={onEnter}
      onMouseLeave={onLeave}
      role="dialog"
      style={compact ? undefined : { top, left, width }}
      tabIndex={0}
    >
      {compact ? (
        <div className="mx-auto mb-3 h-1 w-10 rounded-full bg-kumo-fill" />
      ) : null}
      <div className="flex items-start justify-between gap-3">
        <div className="grid min-w-0 gap-0.5">
          {result.loading ? (
            <>
              <div className="h-4 w-24 animate-pulse rounded bg-kumo-tint" />
              <div className="h-3 w-32 animate-pulse rounded bg-kumo-tint" />
            </>
          ) : (
            <h2 className="truncate text-sm font-semibold text-kumo-default">
              {result.found ? result.resolvedWord : request.word}
            </h2>
          )}
        </div>
        {compact ? (
          <Button
            aria-label={t("lookup.closePreview")}
            icon={XIcon}
            onClick={(event) => {
              event.stopPropagation();
              onClose();
            }}
            shape="square"
            size="sm"
            variant="ghost"
          />
        ) : null}
      </div>
      {result.loading ? (
        <div
          aria-label={t("lookup.previewLoadingLabel")}
          className="mt-3 grid gap-2"
          role="status"
        >
          <div className="h-3 w-full animate-pulse rounded bg-kumo-tint" />
          <div className="h-3 w-4/5 animate-pulse rounded bg-kumo-tint" />
          <p className="text-xs text-kumo-subtle">
            {t("lookup.previewLoading")}
          </p>
        </div>
      ) : result.failed ? (
        <p className="mt-3 text-sm text-kumo-danger">
          {t("lookup.previewError")}
        </p>
      ) : result.found ? (
        <>
          <div className="mt-2 grid gap-1">
            {result.senses.map((sense, index) => (
              <p
                className="text-sm text-kumo-default"
                key={`${sense}-${index}`}
              >
                {sense}
              </p>
            ))}
          </div>
          <p className="mt-2 text-xs text-kumo-subtle">
            {result.dictionaryName}
            {result.moreCount > 0
              ? ` · ${t("lookup.previewMore", { count: result.moreCount })}`
              : ""}
          </p>
          <p className="mt-3 flex items-center gap-1 text-xs font-medium text-kumo-link">
            {t("lookup.openEntry")}
            <ArrowRightIcon aria-hidden="true" size={12} />
          </p>
        </>
      ) : (
        <>
          <p className="mt-3 text-sm text-kumo-default">
            {t("lookup.noEntry", { word: request.word })}
          </p>
          {result.similar.length > 0 ? (
            <div className="mt-2 flex flex-wrap items-center gap-2">
              <span className="text-xs text-kumo-subtle">
                {t("lookup.similar")}
              </span>
              {result.similar.map((word) => (
                <Button
                  key={word}
                  onClick={(event) => {
                    event.stopPropagation();
                    onSearchWord?.(word);
                  }}
                  size="sm"
                  variant="secondary"
                >
                  {word}
                </Button>
              ))}
            </div>
          ) : null}
          <Button
            className="mt-3 w-full"
            onClick={(event) => {
              event.stopPropagation();
              onSearch();
            }}
            variant="primary"
          >
            {t("lookup.searchForIt")}
          </Button>
        </>
      )}
    </div>,
    document.body,
  );
}
