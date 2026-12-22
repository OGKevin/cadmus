"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Dialog } from "@cloudflare/kumo/components/dialog";
import { Input } from "@cloudflare/kumo/components/input";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Meter } from "@cloudflare/kumo/components/meter";
import { Select } from "@cloudflare/kumo/components/select";
import { Text } from "@cloudflare/kumo/components/text";
import {
  CheckCircleIcon,
  FileTextIcon,
  FileZipIcon,
  UploadSimpleIcon,
  WarningCircleIcon,
  XIcon,
} from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { classifyCompanionFailure, companionErrorCode } from "@/lib/companion";
import {
  deriveUploadName,
  totalUploadBytes,
  uploadLanguageOptions,
  uploadParts,
  validateUploadFiles,
  type UploadRefusal,
  type UploadStart,
} from "@/lib/companion-dictionary-uploads";
import { formatBytes, languageName } from "@/lib/companion-dictionaries";
import { ScrollArea } from "@/components/scroll-area";
import { liveUploadApi, type CompanionUploadApi } from "./api";

export type { CompanionUploadApi } from "./api";

const CONTROL_TIMEOUT_MS = 15_000;

type UploadStatus = "idle" | "uploading" | "checking" | "done";

type ChosenFile = {
  id: number;
  file: File;
  name: string;
  sizeBytes: number;
};

export type DictionaryUploadDialogProps = {
  token: string;
  api?: CompanionUploadApi;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onUploaded: () => void;
  onTokenRejected?: () => void;
  initialFiles?: File[];
  initialName?: string;
  initialLanguage?: string;
};

function UploadDialogShell({ children }: { children: React.ReactNode }) {
  return (
    <Dialog
      className="top-1/2 flex max-h-[calc(100dvh-2rem)] -translate-y-1/2 flex-col overflow-hidden p-0 outline-none sm:top-1/2"
      size="base"
    >
      <ScrollArea contentClassName="flex flex-col gap-4 p-6" edge="inside">
        {children}
      </ScrollArea>
    </Dialog>
  );
}

function isConnectionFailure(error: unknown): boolean {
  if (error instanceof TypeError) return true;
  if (!(error instanceof Error)) return false;
  return error.name === "AbortError" || !("status" in error);
}

function cancelUploadOnDevice(
  token: string,
  api: CompanionUploadApi,
  upload: string,
  onTokenRejected?: () => void,
): Promise<void> {
  return api
    .cancel(token, upload, AbortSignal.timeout(CONTROL_TIMEOUT_MS))
    .catch((caught) => {
      const failure = classifyCompanionFailure(caught);
      if (failure.kind === "unauthorized") onTokenRejected?.();
    });
}

type UploadFlowProps = Omit<
  DictionaryUploadDialogProps,
  "open" | "onOpenChange"
> & {
  onOpenChange: (open: boolean) => void;
  onBusyChange: (busy: boolean) => void;
};

function UploadFlow({
  token,
  api = liveUploadApi,
  onOpenChange,
  onUploaded,
  onTokenRejected,
  initialFiles = [],
  initialName,
  initialLanguage = "",
  onBusyChange,
}: UploadFlowProps) {
  const t = useTranslations("companion.dictionaries.upload");
  const locale = useLocale();
  const fileInputRef = useRef<HTMLInputElement>(null);
  const nextFileId = useRef(initialFiles.length);
  const controllerRef = useRef<AbortController | null>(null);
  const uploadIdRef = useRef<string | null>(null);
  const startInFlightRef = useRef<Promise<UploadStart> | null>(null);
  const pendingCancelRef = useRef<Promise<void> | null>(null);
  const operationRef = useRef(0);
  const statusRef = useRef<UploadStatus>("idle");

  const [files, setFiles] = useState<ChosenFile[]>(() =>
    initialFiles.map((file, index) => ({
      id: index,
      file,
      name: file.name,
      sizeBytes: file.size,
    })),
  );
  const [name, setName] = useState(
    initialName ??
      deriveUploadName(
        initialFiles.map((file) => ({ name: file.name, sizeBytes: file.size })),
      ),
  );
  const [language, setLanguage] = useState(initialLanguage);
  const [nameError, setNameError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<UploadStatus>("idle");
  const [uploadedBytes, setUploadedBytes] = useState(0);
  const [dragOver, setDragOver] = useState(false);

  const issues = validateUploadFiles(files);
  const totalBytes = totalUploadBytes(files);
  const canStart = status === "idle" && files.length > 0 && issues.length === 0;
  const languages = uploadLanguageOptions(locale);

  function updateStatus(next: UploadStatus) {
    statusRef.current = next;
    setStatus(next);
  }

  function enqueueCancel(task: Promise<void>) {
    const previous = pendingCancelRef.current;
    const combined = Promise.allSettled(
      previous ? [previous, task] : [task],
    ).then(() => undefined);
    pendingCancelRef.current = combined;
    void combined.then(() => {
      if (pendingCancelRef.current === combined)
        pendingCancelRef.current = null;
    });
  }

  useEffect(() => {
    onBusyChange(status === "uploading" || status === "checking");
  }, [status, onBusyChange]);

  useEffect(() => {
    return () => {
      operationRef.current += 1;
      const controller = controllerRef.current;
      const upload = uploadIdRef.current;
      const startPromise = startInFlightRef.current;
      const active = statusRef.current === "uploading";
      controllerRef.current = null;
      uploadIdRef.current = null;
      startInFlightRef.current = null;
      controller?.abort();
      if (active && upload) {
        void cancelUploadOnDevice(token, api, upload);
      } else if (active && startPromise) {
        void startPromise
          .then((started) => {
            if (started.refusal || !started.upload) return;
            return cancelUploadOnDevice(token, api, started.upload);
          })
          .catch(() => undefined);
      }
    };
  }, [api, token]);

  function addFiles(list: FileList | File[]) {
    if (status !== "idle") return;
    const selected = Array.from(list);
    if (selected.length === 0) return;
    const added: ChosenFile[] = selected.map((file) => ({
      id: nextFileId.current++,
      file,
      name: file.name,
      sizeBytes: file.size,
    }));
    const nextFiles = [...files, ...added];
    setFiles(nextFiles);
    if (name.trim() === "") {
      setName(deriveUploadName(nextFiles));
    }
    setNameError(null);
    setError(null);
  }

  function removeFile(id: number) {
    setFiles((current) => current.filter((file) => file.id !== id));
    setNameError(null);
    setError(null);
  }

  function handleRefusal(refusal: UploadRefusal) {
    updateStatus("idle");
    setUploadedBytes(0);
    uploadIdRef.current = null;
    if (refusal === "name" || refusal === "nameTaken") {
      setNameError(t(`refusals.${refusal}`));
      setError(null);
    } else {
      setError(t(`refusals.${refusal}`));
    }
  }

  async function startUpload() {
    if (files.length === 0 || issues.length > 0) return;
    if (name.trim() === "") {
      setNameError(t("name.required"));
      return;
    }
    const operation = ++operationRef.current;
    setUploadedBytes(0);
    setError(null);
    setNameError(null);
    updateStatus("uploading");

    const pending = pendingCancelRef.current;
    if (pending) {
      await pending;
      if (operation !== operationRef.current) return;
    }

    const controller = new AbortController();
    controllerRef.current = controller;
    uploadIdRef.current = null;
    let finishSent = false;

    try {
      const startPromise = api.start(
        token,
        {
          name: name.trim(),
          language,
          files: files.map((file) => ({
            name: file.name,
            sizeBytes: file.sizeBytes,
          })),
        },
        AbortSignal.timeout(CONTROL_TIMEOUT_MS),
      );
      startInFlightRef.current = startPromise;
      const started = await startPromise;
      if (startInFlightRef.current === startPromise) {
        startInFlightRef.current = null;
      }
      if (operation !== operationRef.current || controller.signal.aborted) {
        return;
      }
      if (started.refusal) {
        handleRefusal(started.refusal);
        return;
      }
      if (!started.upload || started.maxPartBytes <= 0) {
        throw new TypeError("Invalid upload start response");
      }
      const upload = started.upload;
      uploadIdRef.current = upload;
      let uploaded = 0;
      for (let fileIndex = 0; fileIndex < files.length; fileIndex += 1) {
        const chosen = files[fileIndex];
        for (const part of uploadParts(
          chosen.sizeBytes,
          started.maxPartBytes,
        )) {
          if (operation !== operationRef.current || controller.signal.aborted) {
            return;
          }
          const bytes = await chosen.file
            .slice(part.offset, part.offset + part.length)
            .arrayBuffer();
          if (operation !== operationRef.current || controller.signal.aborted) {
            return;
          }
          await api.sendPart(
            token,
            {
              upload,
              file: fileIndex,
              offset: part.offset,
              data: new Uint8Array(bytes),
            },
            controller.signal,
          );
          if (operation !== operationRef.current || controller.signal.aborted) {
            return;
          }
          uploaded += part.length;
          setUploadedBytes(uploaded);
        }
      }
      uploadIdRef.current = null;
      updateStatus("checking");
      finishSent = true;
      const finished = await api.finish(token, upload, controller.signal);
      if (operation !== operationRef.current || controller.signal.aborted) {
        return;
      }
      if (finished.refusal) {
        handleRefusal(finished.refusal);
        return;
      }
      updateStatus("done");
      onUploaded();
    } catch (caught) {
      if (operation !== operationRef.current || controller.signal.aborted) {
        return;
      }
      const activeUpload = uploadIdRef.current;
      uploadIdRef.current = null;
      if (activeUpload) {
        enqueueCancel(
          cancelUploadOnDevice(token, api, activeUpload, onTokenRejected),
        );
      }
      const failure = classifyCompanionFailure(caught);
      if (failure.kind === "unauthorized") {
        onTokenRejected?.();
        updateStatus("idle");
        return;
      }
      const connectionLost = isConnectionFailure(caught);
      updateStatus("idle");
      if (finishSent && connectionLost) {
        setError(t("checkLost"));
        onUploaded();
        return;
      }
      setError(
        companionErrorCode(caught) === "failed_precondition"
          ? t("uploadBusy")
          : connectionLost
            ? t("connectionLost")
            : failure.message,
      );
    } finally {
      if (controllerRef.current === controller) {
        controllerRef.current = null;
      }
    }
  }

  function cancelUpload() {
    const controller = controllerRef.current;
    const upload = uploadIdRef.current;
    const startPromise = startInFlightRef.current;
    operationRef.current += 1;
    controllerRef.current = null;
    uploadIdRef.current = null;
    startInFlightRef.current = null;
    controller?.abort();
    updateStatus("idle");
    setUploadedBytes(0);
    setError(null);
    let task: Promise<void> | null = null;
    if (upload) {
      task = cancelUploadOnDevice(token, api, upload, onTokenRejected);
    } else if (startPromise) {
      task = startPromise
        .then((started) => {
          if (started.refusal || !started.upload) return;
          return cancelUploadOnDevice(
            token,
            api,
            started.upload,
            onTokenRejected,
          );
        })
        .catch(() => undefined);
    }
    if (task) enqueueCancel(task);
  }

  const percent =
    totalBytes > 0
      ? Math.min(100, Math.round((uploadedBytes / totalBytes) * 100))
      : 0;

  return (
    <>
      <Dialog.Title className="text-lg font-semibold">
        {t("title")}
      </Dialog.Title>
      <Dialog.Description className="text-sm text-kumo-subtle">
        {t("description")}
      </Dialog.Description>

      {status === "idle" ? (
        <>
          <div
            className={`flex flex-col items-center gap-2 rounded-lg border border-dashed px-4 py-5 text-center ${
              dragOver
                ? "border-kumo-brand bg-kumo-tint"
                : "border-kumo-line bg-kumo-tint"
            }`}
            onDragLeave={() => setDragOver(false)}
            onDragOver={(event) => {
              event.preventDefault();
              setDragOver(true);
            }}
            onDrop={(event) => {
              event.preventDefault();
              setDragOver(false);
              addFiles(event.dataTransfer.files);
            }}
          >
            <UploadSimpleIcon
              aria-hidden="true"
              className="text-kumo-subtle"
              size={28}
            />
            <Text variant="secondary" size="sm">
              {t("dropPrompt")}
            </Text>
            <input
              accept=".zip,.dict,.dict.dz,.dz,.index"
              aria-label={t("chooseFilesLabel")}
              className="sr-only"
              multiple
              onChange={(event) => {
                if (event.target.files) addFiles(event.target.files);
                event.target.value = "";
              }}
              ref={fileInputRef}
              type="file"
            />
            <Button
              icon={UploadSimpleIcon}
              onClick={() => fileInputRef.current?.click()}
              type="button"
              variant="secondary"
            >
              {t("chooseFiles")}
            </Button>
            <Text variant="secondary" size="sm">
              {t("supportedTypes")}
            </Text>
          </div>

          {files.length > 0 ? (
            <ul className="flex flex-col gap-1">
              {files.map((file) => {
                const FileIcon = file.name.toLowerCase().endsWith(".zip")
                  ? FileZipIcon
                  : FileTextIcon;
                return (
                  <li
                    className="flex items-center justify-between gap-2 rounded-md bg-kumo-tint px-3 py-2"
                    key={file.id}
                  >
                    <span className="flex min-w-0 items-center gap-2">
                      <FileIcon
                        aria-hidden="true"
                        className="shrink-0 text-kumo-subtle"
                        size={18}
                      />
                      <span className="truncate text-sm text-kumo-default">
                        {file.name}
                      </span>
                      <span className="shrink-0 text-sm text-kumo-subtle">
                        {formatBytes(file.sizeBytes)}
                      </span>
                    </span>
                    <Button
                      aria-label={t("removeFile", { name: file.name })}
                      icon={XIcon}
                      onClick={() => removeFile(file.id)}
                      shape="square"
                      size="sm"
                      type="button"
                      variant="ghost"
                    />
                  </li>
                );
              })}
            </ul>
          ) : null}

          {issues.length > 0 ? (
            <div
              className="flex flex-col gap-1 rounded-lg bg-kumo-danger-tint p-3"
              role="alert"
            >
              {issues.map((issue, index) => (
                <span
                  className="flex items-start gap-2 text-sm text-kumo-danger"
                  key={`${issue.kind}-${index}`}
                >
                  <WarningCircleIcon
                    aria-hidden="true"
                    className="mt-0.5 shrink-0"
                    size={16}
                  />
                  <span>
                    {issue.kind === "unsupported"
                      ? t("issues.unsupported", {
                          names: issue.names.join(", "),
                        })
                      : issue.kind === "indexMismatch"
                        ? t("issues.indexMismatch", {
                            expected: issue.expected,
                          })
                        : t(`issues.${issue.kind}`)}
                  </span>
                </span>
              ))}
            </div>
          ) : null}

          {error ? (
            <div
              className="flex items-start gap-2 rounded-lg bg-kumo-danger-tint p-3 text-sm text-kumo-danger"
              role="alert"
            >
              <WarningCircleIcon
                aria-hidden="true"
                className="mt-0.5 shrink-0"
                size={16}
              />
              <span>{error}</span>
            </div>
          ) : null}

          <Input
            description={t("name.description")}
            error={nameError ?? undefined}
            label={t("name.label")}
            onChange={(event) => {
              setName(event.target.value);
              if (nameError) setNameError(null);
            }}
            placeholder={t("name.placeholder")}
            value={name}
          />

          <Select
            className="w-full"
            description={t("language.description")}
            label={t("language.label")}
            onValueChange={(next) =>
              setLanguage(
                typeof next === "string" && next !== "any" ? next : "",
              )
            }
            placeholder={t("language.placeholder")}
            renderValue={(selected) =>
              selected && selected !== "any"
                ? languageName(String(selected), locale) || String(selected)
                : t("language.placeholder")
            }
            value={language || "any"}
          >
            <Select.Option value="any">
              {t("language.placeholder")}
            </Select.Option>
            {languages.map((code) => (
              <Select.Option key={code} value={code}>
                {languageName(code, locale)}
              </Select.Option>
            ))}
          </Select>
        </>
      ) : null}

      {status === "uploading" ? (
        <div className="flex flex-col gap-3">
          <Meter
            customValue={t("uploading.progress", {
              uploaded: formatBytes(uploadedBytes),
              total: formatBytes(totalBytes),
              percent,
            })}
            label={t("uploading.label")}
            value={percent}
          />
          <Text variant="secondary" size="sm">
            {t("uploading.keepOpen")}
          </Text>
        </div>
      ) : null}

      {status === "checking" ? (
        <div className="flex items-start gap-3 rounded-lg bg-kumo-tint p-4">
          <Loader aria-label={t("checking.label")} size={20} />
          <div className="flex min-w-0 flex-col gap-1">
            <Text size="sm">{t("checking.label")}</Text>
            <Text variant="secondary" size="sm">
              {t("checking.hint")}
            </Text>
          </div>
        </div>
      ) : null}

      {status === "done" ? (
        <div className="flex flex-col items-start gap-2 rounded-lg bg-kumo-success-tint p-4">
          <CheckCircleIcon
            aria-hidden="true"
            className="text-kumo-success"
            size={28}
          />
          <Text as="h3" variant="heading">
            {t("done.title")}
          </Text>
          <Text variant="secondary" size="sm">
            {t("done.description", {
              name: name.trim() || deriveUploadName(files),
            })}
          </Text>
          <Text variant="secondary" size="sm">
            {t("done.indexing")}
          </Text>
        </div>
      ) : null}

      {status === "checking" ? null : (
        <div className="flex flex-wrap justify-end gap-2">
          {status === "idle" ? (
            <>
              <Button
                onClick={() => onOpenChange(false)}
                type="button"
                variant="secondary"
              >
                {t("cancel")}
              </Button>
              <Button
                disabled={!canStart}
                onClick={() => void startUpload()}
                type="button"
                variant="primary"
              >
                {t("uploadAction")}
              </Button>
            </>
          ) : null}
          {status === "uploading" ? (
            <Button
              onClick={() => void cancelUpload()}
              type="button"
              variant="secondary"
            >
              {t("cancelUpload")}
            </Button>
          ) : null}
          {status === "done" ? (
            <Button
              onClick={() => onOpenChange(false)}
              type="button"
              variant="primary"
            >
              {t("doneAction")}
            </Button>
          ) : null}
        </div>
      )}
    </>
  );
}

export function DictionaryUploadDialog({
  open,
  onOpenChange,
  ...props
}: DictionaryUploadDialogProps) {
  const busyRef = useRef(false);

  function changeOpen(next: boolean) {
    if (!next && busyRef.current) return;
    onOpenChange(next);
  }

  return (
    <Dialog.Root open={open} onOpenChange={changeOpen}>
      <UploadDialogShell>
        <UploadFlow
          {...props}
          onBusyChange={(busy) => {
            busyRef.current = busy;
          }}
          onOpenChange={onOpenChange}
        />
      </UploadDialogShell>
    </Dialog.Root>
  );
}
