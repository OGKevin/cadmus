"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import { ArrowClockwiseIcon } from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import type { LogFile, LogSummary } from "@/lib/companion";
import { formatBytes, formatLogDatetime } from "@/lib/companion-logs";
import type { LoadState } from "./use-log-list";

/** Bytes a load has covered, counted from the end it started at. */
function scannedBytes({ direction, scanned, size }: LoadState): number {
  return Math.max(direction === "backward" ? size - scanned : scanned, 0);
}

function LoadProgress({
  load,
  onStop,
}: {
  load: LoadState;
  onStop: () => void;
}) {
  const t = useTranslations("companion");
  return (
    <>
      <Loader size="sm" aria-label={t("logsLoading")} />
      <Text variant="secondary" size="xs" role="status">
        {t("logsScanned", {
          scanned: formatBytes(scannedBytes(load)),
          size: formatBytes(load.size),
        })}
      </Text>
      <Button type="button" size="xs" variant="secondary" onClick={onStop}>
        {t("logsStop")}
      </Button>
    </>
  );
}

function SummaryText({ summary }: { summary: LogSummary }) {
  const t = useTranslations("companion");
  if (!summary.done) {
    return (
      <Text variant="secondary" size="xs">
        {t("logsScanning", {
          scanned: formatBytes(summary.scanned),
          size: formatBytes(summary.size),
        })}
      </Text>
    );
  }
  return (
    <>
      <Text variant="secondary" size="xs">
        {t("logsSummary", {
          lines: summary.lines,
          size: formatBytes(summary.size),
        })}
      </Text>
      {summary.firstTimestamp && summary.lastTimestamp ? (
        <span className="hidden @3xl:flex">
          <Text variant="secondary" size="xs" as="span">
            {t("logsRange", {
              first: formatLogDatetime(summary.firstTimestamp),
              last: formatLogDatetime(summary.lastTimestamp),
            })}
          </Text>
        </span>
      ) : null}
    </>
  );
}

/** Progress of the running load, facts about the log, and errors. */
export function StatusBar({
  log,
  load,
  summary,
  summaryError,
  error,
  snapshot,
  onStop,
  onContinue,
  onRefresh,
  onRetrySummary,
}: {
  log: LogFile;
  load: LoadState | null;
  summary: LogSummary | null;
  summaryError: boolean;
  error: string | null;
  snapshot: string | null;
  onStop: () => void;
  /** Set when Stop or an error ended a load before it was done. */
  onContinue: (() => void) | null;
  onRefresh: () => void;
  onRetrySummary: () => void;
}) {
  const t = useTranslations("companion");
  return (
    <div className="flex min-h-7 flex-wrap items-center gap-x-3 gap-y-1 border-t border-kumo-line px-2 py-0.5">
      {load ? <LoadProgress load={load} onStop={onStop} /> : null}
      {summary ? <SummaryText summary={summary} /> : null}
      {log.current && snapshot ? (
        <Text variant="secondary" size="xs">
          {t("logsSnapshot", { time: snapshot })}
        </Text>
      ) : null}
      {summaryError ? (
        <>
          <Text variant="secondary" size="xs">
            {t("logsLoadError")}
          </Text>
          <Button
            type="button"
            size="xs"
            variant="secondary"
            onClick={onRetrySummary}
          >
            {t("retry")}
          </Button>
        </>
      ) : null}
      {error ? (
        <Text variant="secondary" size="xs">
          {error}
        </Text>
      ) : null}
      {onContinue ? (
        <Button
          type="button"
          size="xs"
          variant="secondary"
          onClick={onContinue}
        >
          {t("logsContinue")}
        </Button>
      ) : null}
      {log.current ? (
        <span className="ml-auto">
          <Button
            type="button"
            size="xs"
            variant="ghost"
            icon={ArrowClockwiseIcon}
            disabled={load !== null}
            onClick={onRefresh}
          >
            {t("logsRefresh")}
          </Button>
        </span>
      ) : null}
    </div>
  );
}
