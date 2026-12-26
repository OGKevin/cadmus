"use client";

import { Badge } from "@/components/badge";
import { Button } from "@cloudflare/kumo/components/button";
import { Checkbox } from "@cloudflare/kumo/components/checkbox";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import { ShikiProvider } from "@cloudflare/kumo/code";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import type { LogFile, LogSummary } from "@/lib/companion";
import { describeLogLine, formatBytes } from "@/lib/companion-logs";
import type { CompanionLogsApi } from "./api";
import { JsonLine, LogLineSummary } from "./json-line";
import { LogFilterBar } from "./log-filter-bar";
import { useDebouncedFilter } from "./use-debounced-filter";
import { useLineSelection, type TouchGesture } from "./use-line-selection";
import { useLogList } from "./use-log-list";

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
  const [expanded, setExpanded] = useState<Set<number>>(new Set());
  const debounced = useDebouncedFilter();
  const scrollRef = useRef<HTMLDivElement>(null);
  const touchGesture = useRef<TouchGesture | null>(null);
  const list = useLogList({
    token,
    log,
    api,
    filter: debounced.filter,
    onTokenRejected,
    scrollRef,
    touchGesture,
  });
  const { busy, lines, virtualizer, error, snapshot, older, newer } = list;
  const locked = busy !== null;
  const selection = useLineSelection({
    lines,
    scrollRef,
    touchGesture,
    locked,
  });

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

  const scannedBytes = busy
    ? Math.max(
        busy.direction === "backward" ? busy.size - busy.scanned : busy.scanned,
        0,
      )
    : 0;

  return (
    <ShikiProvider engine="javascript" languages={["json"]}>
      <div className="flex min-h-0 w-full flex-1 flex-col gap-3 p-1">
        <div className="flex flex-wrap items-center gap-2">
          <Button type="button" variant="secondary" onClick={back}>
            {t("logsBack")}
          </Button>
          <Button
            type="button"
            variant="secondary"
            disabled={locked}
            onClick={list.loadEnd}
          >
            {t("logsJumpEnd")}
          </Button>
          <Button
            type="button"
            variant="secondary"
            disabled={locked}
            onClick={list.loadStart}
          >
            {t("logsJumpStart")}
          </Button>
          {log.current ? (
            <Button
              type="button"
              variant="secondary"
              disabled={locked}
              onClick={() => {
                list.loadEnd();
                setSummaryError(false);
                setSummaryAttempt((attempt) => attempt + 1);
              }}
            >
              {t("logsRefresh")}
            </Button>
          ) : null}
          {busy ? (
            <Button type="button" variant="secondary" onClick={list.stopLoad}>
              {t("logsStop")}
            </Button>
          ) : null}
        </div>
        {busy ? (
          <div role="status" className="flex items-center gap-2">
            <Loader size="sm" aria-label={t("logsLoading")} />
            <Text variant="secondary">
              {t("logsScanned", {
                scanned: formatBytes(scannedBytes),
                size: formatBytes(busy.size),
              })}
            </Text>
          </div>
        ) : null}
        {log.current && snapshot ? (
          <Text variant="secondary">
            {t("logsSnapshot", { time: snapshot })}
          </Text>
        ) : null}
        <LogFilterBar
          levels={debounced.levels}
          onToggleLevel={debounced.toggleLevel}
          targets={debounced.targets}
          onTargetsChange={debounced.setTargets}
          summaryTargets={summary?.targets}
          text={debounced.text}
          onTextChange={debounced.setText}
          onTextApply={debounced.applyText}
          locked={locked}
        />
        {summaryError ? (
          <div className="flex items-center gap-2">
            <Text variant="secondary">{t("logsLoadError")}</Text>
            <Button
              type="button"
              variant="secondary"
              onClick={() => {
                setSummaryError(false);
                setSummaryAttempt((attempt) => attempt + 1);
              }}
            >
              {t("retry")}
            </Button>
          </div>
        ) : null}
        {summary ? (
          <Text variant="secondary">
            {summary.done
              ? t("logsSummary", {
                  lines: summary.lines,
                  size: formatBytes(summary.size),
                  first: summary.firstTimestamp || "—",
                  last: summary.lastTimestamp || "—",
                })
              : t("logsScanning", {
                  scanned: formatBytes(summary.scanned),
                  size: formatBytes(summary.size),
                })}
          </Text>
        ) : null}
        {error ? <Text variant="secondary">{error}</Text> : null}
        <div
          ref={scrollRef}
          onScroll={list.loadOlderAtTop}
          onPointerDown={selection.onListPointerDown}
          onPointerMove={selection.onListPointerMove}
          onPointerUp={selection.onListPointerUp}
          onPointerCancel={selection.onListPointerCancel}
          aria-busy={busy !== null}
          style={{ overflowAnchor: "none" }}
          className="min-h-0 flex-1 overflow-y-auto rounded-xl border border-kumo-line bg-kumo-base font-mono text-xs"
        >
          <div
            style={{
              height: `${virtualizer.getTotalSize()}px`,
              position: "relative",
            }}
          >
            {virtualizer.getVirtualItems().map((item) => {
              const line = lines[item.index];
              if (!line) return null;
              const row = describeLogLine(line.text);
              const open = expanded.has(line.offset);
              const cut =
                line.cutFrom > 0
                  ? t("logsLineCut", { size: formatBytes(line.cutFrom) })
                  : "";
              return (
                <div
                  key={item.key}
                  data-index={item.index}
                  data-log-offset={line.offset}
                  ref={(node) => {
                    if (node) virtualizer.measureElement(node);
                  }}
                  onPointerEnter={
                    selection.selecting && !locked
                      ? () => selection.extendSelection(line.offset)
                      : undefined
                  }
                  style={{
                    position: "absolute",
                    top: 0,
                    left: 0,
                    width: "100%",
                    transform: `translateY(${item.start}px)`,
                  }}
                  className={`border-b border-kumo-line px-2 py-1 ${
                    selection.selecting ? "cursor-pointer select-none" : ""
                  }`}
                >
                  <div className="flex items-start gap-1">
                    {selection.selecting ? (
                      <div
                        data-log-checkbox
                        style={{ touchAction: "none" }}
                        className="flex w-11 shrink-0 self-stretch justify-center"
                      >
                        <Checkbox
                          className="pointer-events-none mt-1"
                          aria-label={line.text.slice(0, 120)}
                          disabled={locked}
                          checked={selection.picked.has(line.offset)}
                          onCheckedChange={() =>
                            selection.togglePicked(line.offset)
                          }
                        />
                      </div>
                    ) : null}
                    <div className="min-w-0 flex-1">
                      {row ? (
                        selection.selecting ? (
                          <div className="flex w-full flex-wrap items-baseline gap-2 px-1 py-0.5">
                            <LogLineSummary row={row} />
                          </div>
                        ) : (
                          <JsonLine
                            row={row}
                            open={open}
                            disabled={locked}
                            cut={cut}
                            onToggle={() =>
                              setExpanded((current) => {
                                const next = new Set(current);
                                if (next.has(line.offset))
                                  next.delete(line.offset);
                                else next.add(line.offset);
                                return next;
                              })
                            }
                            showEntry={t("logsShowEntry")}
                            hideEntry={t("logsHideEntry")}
                            copy={t("logsCopy")}
                            copied={t("logsCopied")}
                          />
                        )
                      ) : (
                        <span className="whitespace-pre-wrap break-all">
                          {line.text}
                        </span>
                      )}
                    </div>
                    {cut ? <Badge>{cut}</Badge> : null}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            variant={selection.selecting ? "primary" : "secondary"}
            aria-pressed={selection.selecting}
            disabled={locked}
            onClick={selection.toggleSelecting}
          >
            {selection.selecting ? t("logsDone") : t("logsSelectLines")}
          </Button>
          {selection.selecting ? (
            <>
              <Button
                type="button"
                disabled={locked || selection.pickedLines.length === 0}
                onClick={() => void selection.copyPicked()}
              >
                {t("logsCopyLines", { count: selection.pickedLines.length })}
              </Button>
              {selection.copiedPicked === null ? null : (
                <Text variant="secondary" role="status">
                  {t("logsCopiedLines", { count: selection.copiedPicked })}
                </Text>
              )}
            </>
          ) : null}
          <Button
            type="button"
            variant="secondary"
            disabled={locked || older === null}
            onClick={list.loadOlder}
          >
            {t("logsLoadOlder")}
          </Button>
          <Button
            type="button"
            variant="secondary"
            disabled={locked || newer === null}
            onClick={list.loadNewer}
          >
            {t("logsLoadNewer")}
          </Button>
          {older === null && lines.length === 0 && !busy ? (
            <Text variant="secondary">{t("logsNoLines")}</Text>
          ) : null}
        </div>
      </div>
    </ShikiProvider>
  );
}
