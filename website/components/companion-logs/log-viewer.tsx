"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { TooltipProvider } from "@cloudflare/kumo/components/tooltip";
import { ShikiProvider } from "@cloudflare/kumo/code";
import { ArrowLeftIcon } from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { LogFile, LogSeverity, LogSummary } from "@/lib/companion";
import { fieldValues, targetTree } from "@/lib/companion-logs";
import {
  NO_FILTER,
  applyFilter,
  toggleLevel,
  type FilterAction,
} from "@/lib/log-filter";
import { loadedNames, type SearchNames } from "@/lib/log-search";
import type { CompanionLogsApi } from "./api";
import type { RowActions } from "./field-menu";
import { FilterChips } from "./filter-chips";
import { LevelControls } from "./level-controls";
import { LogSearch } from "./log-search";
import { LogTable } from "./log-table";
import { LogToolbar } from "./log-toolbar";
import { StatusBar } from "./status-bar";
import { useLineSelection, type TouchGesture } from "./use-line-selection";
import { useLogColumns } from "./use-log-columns";
import { useLogList } from "./use-log-list";

const EMPTY_NAMES: SearchNames = {
  levels: [],
  targets: [],
  fields: [],
  values: new Map(),
};

export function LogViewer({
  token,
  log,
  api,
  onBack,
  onTokenRejected,
}: {
  token?: string;
  log: LogFile;
  api: CompanionLogsApi;
  onBack: () => void;
  onTokenRejected?: () => void;
}) {
  const t = useTranslations("companion");
  const [summary, setSummary] = useState<LogSummary | null>(null);
  const [summaryAttempt, setSummaryAttempt] = useState(0);
  const [summaryError, setSummaryError] = useState(false);
  const [wrap, setWrap] = useState(false);
  const [filter, setFilter] = useState(NO_FILTER);
  const columnActions = useLogColumns();
  const scrollRef = useRef<HTMLDivElement>(null);
  const touchGesture = useRef<TouchGesture | null>(null);
  const isLauncher = log.kind === "launcher";
  const list = useLogList({
    token,
    log,
    api,
    filter,
    onTokenRejected,
    scrollRef,
    touchGesture,
  });
  const { busy, lines, error, snapshot } = list;
  const scan = busy?.quiet ? null : busy;
  const locked = scan !== null;
  const selection = useLineSelection({
    lines,
    scrollRef,
    touchGesture,
    locked,
  });

  const names = useMemo<SearchNames>(() => {
    if (isLauncher) return EMPTY_NAMES;
    if (!summary) return loadedNames(lines);
    return {
      levels: summary.levels,
      targets: targetTree(summary.targets),
      fields: summary.fields,
      values: fieldValues(lines),
    };
  }, [isLauncher, summary, lines]);

  const applyAction = useCallback((action: FilterAction) => {
    setFilter((current) => applyFilter(current, action));
  }, []);

  const toggleLevelFilter = useCallback((level: LogSeverity) => {
    setFilter((current) => toggleLevel(current, level));
  }, []);

  const actions = useMemo<RowActions>(
    () => ({ ...columnActions, applyFilter: applyAction }),
    [columnActions, applyAction],
  );

  useEffect(() => {
    if (!token) return;
    const controller = new AbortController();
    api
      .summarizeLog(
        token,
        log.id,
        (next) => setSummary(next),
        controller.signal,
      )
      .catch(() => {
        if (!controller.signal.aborted) setSummaryError(true);
      });
    return () => controller.abort();
  }, [token, log.id, api, summaryAttempt]);

  function back() {
    list.stopLoad();
    onBack();
  }

  function retrySummary() {
    setSummaryError(false);
    setSummaryAttempt((attempt) => attempt + 1);
  }

  return (
    <TooltipProvider>
      <ShikiProvider engine="javascript" languages={["json"]}>
        <div className="@container relative flex min-h-0 min-w-0 flex-1 flex-col bg-kumo-base text-kumo-default">
          <div className="flex flex-wrap items-center gap-1.5 border-b border-kumo-line px-2 py-1.5">
            <Button
              size="xs"
              variant="ghost"
              shape="square"
              title={t("logsBack")}
              icon={ArrowLeftIcon}
              onClick={back}
            />
            <span
              title={log.name}
              className="flex min-w-0 flex-1 basis-0 @3xl:max-w-64 @3xl:flex-none @3xl:basis-auto"
            >
              <Text bold truncate>
                {log.name}
              </Text>
            </span>
            <div className="order-last w-full @3xl:order-none @3xl:w-auto @3xl:flex-1">
              <LogSearch names={names} onApply={applyAction} />
            </div>
            {isLauncher ? null : (
              <LevelControls
                selected={filter.levels}
                counts={summary?.levels ?? []}
                onToggle={toggleLevelFilter}
              />
            )}
            <div className="ml-auto flex items-center gap-0.5">
              <LogToolbar
                fields={isLauncher ? [] : (summary?.fields ?? [])}
                actions={columnActions}
                wrap={wrap}
                onWrapChange={setWrap}
                selecting={selection.selecting}
                onToggleSelecting={selection.toggleSelecting}
                onStart={list.loadStart}
                onEnd={list.loadEnd}
                locked={locked}
              />
            </div>
          </div>
          <FilterChips filter={filter} onChange={setFilter} />
          {selection.selecting ? (
            <div className="flex items-center gap-2 border-b border-kumo-line px-2 py-1">
              <Button
                type="button"
                size="xs"
                variant="primary"
                disabled={locked || selection.pickedLines.length === 0}
                onClick={() => void selection.copyPicked()}
              >
                {t("logsCopyLines", { count: selection.pickedLines.length })}
              </Button>
              <Button
                type="button"
                size="xs"
                variant="secondary"
                onClick={selection.toggleSelecting}
              >
                {t("logsDone")}
              </Button>
              {selection.copiedPicked === null ? (
                <>
                  <span className="pointer-coarse:hidden">
                    <Text variant="secondary" size="xs" as="span">
                      {t("logsSelectHintMouse")}
                    </Text>
                  </span>
                  <span className="hidden pointer-coarse:inline">
                    <Text variant="secondary" size="xs" as="span">
                      {t("logsSelectHintTouch")}
                    </Text>
                  </span>
                </>
              ) : (
                <Text variant="secondary" size="xs" role="status">
                  {t("logsCopiedLines", { count: selection.copiedPicked })}
                </Text>
              )}
            </div>
          ) : null}
          <LogTable
            lines={lines}
            place={list.place}
            scrollRef={scrollRef}
            onScroll={list.loadAtEdge}
            selection={selection}
            actions={actions}
            wrap={wrap}
            locked={locked}
            load={busy}
            hasOlder={list.hasOlder}
            hasNewer={list.hasNewer}
            empty={list.empty}
            size={list.size}
            searchText={filter.text}
          />
          <StatusBar
            log={log}
            load={scan}
            summary={summary}
            summaryError={summaryError}
            error={error}
            snapshot={snapshot}
            onStop={list.stopLoad}
            onContinue={list.continueLoad}
            onRefresh={() => {
              list.loadEnd();
              retrySummary();
            }}
            onRetrySummary={retrySummary}
          />
        </div>
      </ShikiProvider>
    </TooltipProvider>
  );
}
