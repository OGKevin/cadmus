"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { Button } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { CategoryList } from "@/components/companion-categories/index";
import {
  addLibrary,
  applySetting,
  classifyCompanionFailure,
  getFile,
  isLibraryRemove,
  isUnauthorized,
  listDirectory,
  listSettings,
  removeLibrary,
  shouldReloadAfterLibraryChange,
  takeQueuedUpdate,
  updateSetting,
  type Category,
  type SettingInput,
} from "@/lib/companion";

export function CompanionEditor({
  token,
  categories: initialCategories,
  onTokenRejected,
}: {
  token?: string;
  categories?: Category[];
  onTokenRejected?: () => void;
}) {
  const t = useTranslations("companion");
  const live = initialCategories === undefined;
  const [categories, setCategories] = useState<Category[] | null>(
    initialCategories ?? null,
  );
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [pendingId, setPendingId] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const saving = useRef(false);
  const queued = useRef(new Map<string, SettingInput>());
  const alive = useRef(true);
  const categoriesRef = useRef(initialCategories ?? null);
  const [saved, setSaved] = useState<{ id: string; tick: number } | null>(null);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  useEffect(() => {
    if (!live || !token) return;
    let cancelled = false;
    listSettings(token)
      .then((next) => {
        if (cancelled) return;
        categoriesRef.current = next;
        setCategories(next);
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
    categoriesRef.current = null;
    setCategories(null);
    setLoadError(null);
    setAttempt((value) => value + 1);
  }

  function noteSaved(id: string) {
    setSaved((current) => ({
      id,
      tick: current?.id === id ? current.tick + 1 : 1,
    }));
  }

  function showCategories(next: Category[]) {
    let view = next;
    for (const [id, value] of queued.current) {
      view = applySetting(view, id, value);
    }
    setCategories(view);
  }

  function finishSave(id: string, failed: boolean) {
    if (!alive.current) return;
    saving.current = false;
    setPendingId(null);
    if (!failed) noteSaved(id);
    const follow = takeQueuedUpdate(queued.current, categoriesRef.current);
    if (follow) onUpdate(follow[0], follow[1]);
  }

  async function reloadSettings() {
    if (!token) return;
    const next = await listSettings(token);
    if (!alive.current) return;
    categoriesRef.current = next;
    showCategories(next);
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

  function onAddLibrary(path: string) {
    if (saving.current || !token) return;
    saving.current = true;
    setPendingId("AddLibrary");
    setSaveError(null);
    addLibrary(token, {
      name: "",
      path: { path },
      finished: { selected: "", options: [] },
    })
      .then(() => reloadSettings())
      .then(() => finishSave("AddLibrary", false))
      .catch((error) => {
        const failure = classifyCompanionFailure(error);
        if (failure.kind === "unauthorized") {
          onTokenRejected?.();
          return;
        }
        if (alive.current) setSaveError(failure.message);
        finishSave("AddLibrary", true);
      });
  }

  function onUpdate(id: string, value: SettingInput) {
    const current = categoriesRef.current;
    if (!current) return;
    if (saving.current) {
      queued.current.set(id, value);
      showCategories(current);
      return;
    }
    const setting = current
      .flatMap((category) => category.settings)
      .find((item) => item.id === id);
    if (!setting) return;

    const previous = current;
    const next = applySetting(current, id, value);
    categoriesRef.current = next;
    saving.current = true;
    setPendingId(id);
    setSaveError(null);
    showCategories(next);

    if (!token) {
      finishSave(id, false);
      return;
    }

    const change = isLibraryRemove(value) ? "remove" : "update";
    const request =
      change === "remove"
        ? removeLibrary(token, setting)
        : updateSetting(token, setting, value);
    request
      .then(() =>
        shouldReloadAfterLibraryChange(change) ? reloadSettings() : undefined,
      )
      .then(() => finishSave(id, false))
      .catch((error) => {
        if (!alive.current) return;
        const failure = classifyCompanionFailure(error);
        if (failure.kind === "unauthorized") {
          onTokenRejected?.();
          return;
        }
        categoriesRef.current = previous;
        showCategories(previous);
        setSaveError(failure.message);
        finishSave(id, true);
      });
  }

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
      {!loadError && !categories ? (
        <Text variant="secondary">{t("loading")}</Text>
      ) : null}
      {categories ? (
        <>
          {saveError ? (
            <>
              <Text variant="error">{t("saveError")}</Text>
              <Text variant="secondary">{saveError}</Text>
            </>
          ) : null}
          <CategoryList
            categories={categories}
            pendingId={pendingId}
            saved={saved}
            onAddLibrary={token ? onAddLibrary : undefined}
            onGetFile={token ? onGetFile : undefined}
            onListDirectory={token ? onListDirectory : undefined}
            onUpdate={onUpdate}
          />
        </>
      ) : null}
    </div>
  );
}
