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
  | { state: "idle" }
  | { state: "running"; read: number; total: number };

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

  function toggle(id: string) {
    setSelected((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  async function onDownload() {
    if (!token || selected.size === 0 || download.state !== "idle") return;
    setDownloadError(null);
    const abort = new AbortController();
    downloadAbort.current = abort;
    setDownload({ state: "running", read: 0, total: 0 });
    const chunks: Uint8Array<ArrayBuffer>[] = [];
    let fileName = "";
    try {
      await api.downloadLogs(
        token,
        [...selected],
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
    <div className="flex min-h-0 w-full flex-1 flex-col gap-4 p-1">
      <div className="flex flex-wrap items-center gap-3">
        <Text>{t("logsSelected", { count: selected.size })}</Text>
        <Button
          type="button"
          variant="primary"
          disabled={selected.size === 0 || busy}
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
          <Button type="button" variant="secondary" onClick={cancelDownload}>
            {t("cancel")}
          </Button>
        ) : null}
        <Button
          type="button"
          variant="secondary"
          disabled={busy}
          onClick={() => {
            setLogs(null);
            setLoadError(null);
            setAttempt((value) => value + 1);
          }}
        >
          {t("logsRefresh")}
        </Button>
      </div>
      {downloadError ? <Text variant="secondary">{downloadError}</Text> : null}
      {loadError ? (
        <div className="flex flex-col gap-1">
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
        <Empty size="sm" title={t("logsEmpty")} />
      ) : null}
      {logs && logs.length > 0 ? (
        <LogFileList
          busy={busy}
          logs={logs}
          selected={selected}
          onToggle={toggle}
          onOpen={(log) => (controlled ? onOpen(log.id) : setOwnId(log.id))}
        />
      ) : null}
    </div>
  );
}
