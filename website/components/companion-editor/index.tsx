"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { Button } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { SettingsSections } from "@/components/companion-categories/index";
import {
  classifyCompanionFailure,
  getFile,
  getSettings,
  isUnauthorized,
  listDirectory,
  updateSettings,
  type SettingsDocument,
  type SettingsPatch,
} from "@/lib/companion";

export function CompanionEditor({
  token,
  settings: initialSettings,
  onTokenRejected,
}: {
  token?: string;
  settings?: SettingsDocument;
  onTokenRejected?: () => void;
}) {
  const t = useTranslations("companion");
  const live = initialSettings === undefined;
  const [settings, setSettings] = useState<SettingsDocument | null>(
    initialSettings ?? null,
  );
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [pending, setPending] = useState<ReadonlySet<string>>(() => new Set());
  const [attempt, setAttempt] = useState(0);
  const queue = useRef<Promise<void>>(Promise.resolve());
  const alive = useRef(true);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  useEffect(() => {
    if (!live || !token) return;
    let cancelled = false;
    getSettings(token)
      .then((next) => {
        if (cancelled) return;
        setSettings(next);
      })
      .catch((error) => {
        if (cancelled) return;
        const failure = classifyCompanionFailure(error);
        if (failure.kind === "unauthorized") {
          onTokenRejected?.();
          return;
        }
        setLoadError(failure.message);
      });
    return () => {
      cancelled = true;
    };
  }, [live, token, attempt, onTokenRejected]);

  function retry() {
    setSettings(null);
    setLoadError(null);
    setAttempt((value) => value + 1);
  }

  const rejectUnauthorized = useCallback(
    (error: unknown): never => {
      if (isUnauthorized(error)) onTokenRejected?.();
      throw error;
    },
    [onTokenRejected],
  );

  const onListDirectory = useCallback(
    (path: string, extensions?: string[]) => {
      if (!token) return Promise.reject(new Error("Companion request failed"));
      return listDirectory(token, path, extensions).catch(rejectUnauthorized);
    },
    [token, rejectUnauthorized],
  );

  const onGetFile = useCallback(
    (path: string) => {
      if (!token) return Promise.reject(new Error("Companion request failed"));
      return getFile(token, path).catch(rejectUnauthorized);
    },
    [token, rejectUnauthorized],
  );

  const enqueue = useCallback(
    (key: string, run: (current: string) => Promise<SettingsDocument>) => {
      if (!token) return;
      setPending((current) => new Set(current).add(key));
      setSaveError(null);
      queue.current = queue.current
        .then(() => run(token))
        .then(
          (next) => {
            if (alive.current) setSettings(next);
          },
          (error: unknown) => {
            if (!alive.current) return;
            const failure = classifyCompanionFailure(error);
            if (failure.kind === "unauthorized") {
              onTokenRejected?.();
              return;
            }
            setSaveError(failure.message);
          },
        )
        .finally(() => {
          if (!alive.current) return;
          setPending((current) => {
            const next = new Set(current);
            next.delete(key);
            return next;
          });
        });
    },
    [token, onTokenRejected],
  );

  const onPatch = useCallback(
    (key: string, patch: SettingsPatch) =>
      enqueue(key, (current) => updateSettings(current, patch)),
    [enqueue],
  );

  const busy = useCallback(
    (key: string) => !token || pending.has(key),
    [token, pending],
  );

  return (
    <div className="mx-auto flex min-h-0 w-full max-w-3xl flex-1 flex-col gap-6 overflow-hidden">
      {loadError ? (
        <div className="flex flex-col items-start gap-3">
          <Text variant="error">{t("loadError")}</Text>
          <Text variant="secondary">{loadError}</Text>
          <Button type="button" variant="secondary" onClick={retry}>
            {t("retry")}
          </Button>
        </div>
      ) : null}
      {!loadError && !settings ? (
        <Text variant="secondary">{t("loading")}</Text>
      ) : null}
      {settings ? (
        <>
          {saveError ? (
            <>
              <Text variant="error">{t("saveError")}</Text>
              <Text variant="secondary">{saveError}</Text>
            </>
          ) : null}
          <SettingsSections
            settings={settings}
            busy={busy}
            onGetFile={token ? onGetFile : undefined}
            onListDirectory={token ? onListDirectory : undefined}
            onPatch={onPatch}
            onRequest={enqueue}
          />
        </>
      ) : null}
    </div>
  );
}
