"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Empty } from "@cloudflare/kumo/components/empty";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { formatBytes, isAbort } from "@/lib/companion-logs";
import {
  companionErrorCode,
  downloadLogs,
  listLogs,
  readLogPage,
  summarizeLog,
  type LogFile,
} from "@/lib/companion";
import type { CompanionLogsApi } from "./api";
import { LogFileList } from "./log-file-list";
import { LogViewer } from "./log-viewer";
import { useFailureMessage } from "./use-failure-message";

export type { CompanionLogsApi } from "./api";

const liveApi: CompanionLogsApi = {
  listLogs,
  readLogPage,
  summarizeLog,
  downloadLogs,
};

type DownloadState =
  { state: "idle" } | { state: "running"; read: number; total: number };

/** Bundle name when the device does not name one. */
const BUNDLE_NAME = "cadmus-logs.zip";

function saveBundle(chunks: Uint8Array<ArrayBuffer>[], fileName: string): void {
  const blob = new Blob(chunks, { type: "application/zip" });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = fileName;
  document.body.append(anchor);
  anchor.click();
  anchor.remove();
  URL.revokeObjectURL(url);
}

export function CompanionLogs({
  token,
  onTokenRejected,
  api = liveApi,
  initialLog = null,
  initialSelected = [],
  openedId: controlledId,
  onOpen,
  onClose,
}: {
  token?: string;
  onTokenRejected?: () => void;
  api?: CompanionLogsApi;
  initialLog?: LogFile | null;
  initialSelected?: string[];
  /** Id of the open log when the parent owns navigation; pair with `onOpen` and `onClose`. */
  openedId?: string | null;
  onOpen?: (id: string) => void;
  onClose?: () => void;
}) {
  const t = useTranslations("companion");
  const [logs, setLogs] = useState<LogFile[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [selected, setSelected] = useState<Set<string>>(
    new Set(initialSelected),
  );
  const [ownId, setOwnId] = useState<string | null>(initialLog?.id ?? null);
  const controlled = onOpen !== undefined;
  const openedId = controlled ? (controlledId ?? null) : ownId;
  const opened =
    openedId === null
      ? null
      : (logs?.find((log) => log.id === openedId) ??
        (initialLog?.id === openedId ? initialLog : null));
  const [download, setDownload] = useState<DownloadState>({ state: "idle" });
  const [downloadError, setDownloadError] = useState<string | null>(null);
  const downloadAbort = useRef<AbortController | null>(null);

  const handleFailure = useFailureMessage(onTokenRejected);

  useEffect(() => {
    if (!token) return;
    let cancelled = false;
    api
      .listLogs(token)
      .then((next) => {
        if (!cancelled) {
          setLogs(next);
          setLoadError(null);
        }
      })
      .catch((error) => {
        if (!cancelled) {
          setLogs(null);
          setLoadError(handleFailure(error));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [token, attempt, handleFailure, api]);

  useEffect(
    () => () => {
      downloadAbort.current?.abort();
    },
    [],
  );

  const listedSelected = logs ? logs.filter((log) => selected.has(log.id)) : [];

  function toggle(id: string) {
    setSelected((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  function toggleAll(checked: boolean) {
    setSelected((current) => {
      const next = new Set(current);
      for (const log of logs ?? []) {
        if (checked) next.add(log.id);
        else next.delete(log.id);
      }
      return next;
    });
  }

  async function onDownload() {
    if (!token || listedSelected.length === 0 || download.state !== "idle") {
      return;
    }
    setDownloadError(null);
    const abort = new AbortController();
    downloadAbort.current = abort;
    setDownload({ state: "running", read: 0, total: 0 });
    const chunks: Uint8Array<ArrayBuffer>[] = [];
    let fileName = "";
    try {
      await api.downloadLogs(
        token,
        listedSelected.map((log) => log.id),
        (event) => {
          if (abort.signal.aborted) return;
          if (event.fileName) fileName = event.fileName;
          if (event.data.byteLength > 0) {
            chunks.push(new Uint8Array(event.data));
          }
          setDownload({
            state: "running",
            read: event.read,
            total: event.total,
          });
        },
        abort.signal,
      );
      if (abort.signal.aborted) return;
      saveBundle(chunks, fileName || BUNDLE_NAME);
    } catch (error) {
      if (!abort.signal.aborted && !isAbort(error)) {
        if (companionErrorCode(error) === "resource_exhausted") {
          setDownloadError(t("logsDownloadBusy"));
        } else {
          setDownloadError(t("logsDownloadError"));
          handleFailure(error);
        }
      }
    } finally {
      if (downloadAbort.current === abort) downloadAbort.current = null;
      if (!abort.signal.aborted) setDownload({ state: "idle" });
    }
  }

  function cancelDownload() {
    downloadAbort.current?.abort();
    downloadAbort.current = null;
    setDownload({ state: "idle" });
  }

  if (opened) {
    return (
      <LogViewer
        key={opened.id}
        token={token}
        log={opened}
        api={api}
        onBack={() => (controlled ? onClose?.() : setOwnId(null))}
        onTokenRejected={onTokenRejected}
      />
    );
  }

  const busy = download.state === "running";

  return (
    <div className="@container flex min-h-0 min-w-0 flex-1 flex-col bg-kumo-base">
      <div className="flex flex-wrap items-center gap-1.5 border-b border-kumo-line px-3 py-1.5">
        <span className="flex-1">
          {logs ? (
            <Text variant="secondary">
              {listedSelected.length === 0
                ? t("logsCount", { count: logs.length })
                : t("logsSelected", {
                    count: listedSelected.length,
                    total: logs.length,
                  })}
            </Text>
          ) : null}
        </span>
        <div className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={busy}
            onClick={() => {
              setLogs(null);
              setLoadError(null);
              setAttempt((value) => value + 1);
            }}
          >
            {t("logsRefresh")}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="primary"
            disabled={listedSelected.length === 0 || busy}
            onClick={onDownload}
          >
            {download.state === "running" ? (
              <span className="inline-flex items-center gap-2">
                <Loader size="sm" aria-label={t("logsLoading")} />
                {t("logsDownloading", {
                  read: formatBytes(download.read),
                  total: formatBytes(download.total),
                })}
              </span>
            ) : (
              t("logsDownload")
            )}
          </Button>
          {busy ? (
            <Button
              type="button"
              size="sm"
              variant="secondary"
              onClick={cancelDownload}
            >
              {t("cancel")}
            </Button>
          ) : null}
        </div>
      </div>
      {downloadError ? (
        <div className="px-4 py-3">
          <Text variant="secondary">{downloadError}</Text>
        </div>
      ) : null}
      {loadError ? (
        <div className="flex flex-col gap-1 px-4 py-3">
          <Text>{t("logsLoadError")}</Text>
          <Text variant="secondary">{loadError}</Text>
        </div>
      ) : null}
      {logs === null && !loadError ? (
        <div className="flex items-center justify-center gap-2 py-8">
          <Loader aria-label={t("logsLoading")} />
          <Text variant="secondary">{t("logsLoading")}</Text>
        </div>
      ) : null}
      {logs && logs.length === 0 ? (
        <div className="p-4">
          <Empty size="sm" title={t("logsEmpty")} />
        </div>
      ) : null}
      {logs && logs.length > 0 ? (
        <LogFileList
          busy={busy}
          logs={logs}
          selected={selected}
          onToggle={toggle}
          onToggleAll={toggleAll}
          onOpen={(log) => (controlled ? onOpen(log.id) : setOwnId(log.id))}
        />
      ) : null}
    </div>
  );
}
