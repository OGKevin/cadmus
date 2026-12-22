"use client";

import { Banner } from "@cloudflare/kumo/components/banner";
import { Button } from "@cloudflare/kumo/components/button";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import { PlusIcon, WarningCircleIcon } from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import {
  classifyCompanionFailure,
  type AvailableDictionary,
  type DictionaryInstall,
  type DictionarySource,
  type DictionariesOverview,
  type InstallOption,
  type InstalledDictionary,
} from "@/lib/companion";
import {
  availableName,
  filterAvailable,
  formatAge,
  languageOptions,
  sourceOptions,
} from "@/lib/companion-dictionaries";
import { ScrollArea } from "@/components/scroll-area";
import { liveDictionariesApi, type CompanionDictionariesApi } from "./api";
import { DeleteDialog, DetailsDialog, EtymologyDialog } from "./dialogs";
import {
  AvailableSection,
  DictionariesTabs,
  InstalledSection,
  type Layout,
  type Tab,
} from "./entries";
import { InProgress, isActiveInstall } from "./progress";
import { DictionariesLookup } from "./lookup";
import { DictionaryUploadDialog, type CompanionUploadApi } from "./upload";

export type { CompanionDictionariesApi } from "./api";

const POLL_MS = 1000;
const PAGE_SIZE = 20;
const COMPACT_WIDTH = 768;

export type CompanionDictionariesProps = {
  token: string;
  api?: CompanionDictionariesApi;
  uploadApi?: CompanionUploadApi;
  onTokenRejected?: () => void;
  initialTab?: Tab;
  initialSearch?: string;
  initialLanguage?: string | null;
  initialSource?: DictionarySource | "all";
  initialLookupQuery?: string;
  initialLookupWord?: string | null;
  initialLookupDictionaryId?: string;
  initialLookupTrail?: string[];
  initialLookupTrailIndex?: number;
};

type DetailsTarget = {
  installed?: InstalledDictionary;
  entry?: AvailableDictionary;
};

export function CompanionDictionaries({
  token,
  api = liveDictionariesApi,
  uploadApi,
  onTokenRejected,
  initialTab = "installed",
  initialSearch = "",
  initialLanguage = null,
  initialSource = "all",
  initialLookupQuery = "",
  initialLookupWord = null,
  initialLookupDictionaryId = "all",
  initialLookupTrail,
  initialLookupTrailIndex,
}: CompanionDictionariesProps) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const alive = useRef(true);
  const rootRef = useRef<HTMLDivElement>(null);
  const overviewRef = useRef<DictionariesOverview | null>(null);
  const overviewVersion = useRef(0);
  const etymologyRequest = useRef(0);

  const [overview, setOverview] = useState<DictionariesOverview | null>(null);
  const [available, setAvailable] = useState<AvailableDictionary[] | null>(
    null,
  );
  const [loaded, setLoaded] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [refreshError, setRefreshError] = useState<string | null>(null);
  const [pollError, setPollError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [tab, setTab] = useState<Tab>(initialTab);
  const [search, setSearch] = useState(initialSearch);
  const [language, setLanguage] = useState<string | null>(initialLanguage);
  const [source, setSource] = useState<DictionarySource | "all">(initialSource);
  const [pageLimit, setPageLimit] = useState(PAGE_SIZE);
  const [width, setWidth] = useState<number | null>(null);
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [etymologyOpen, setEtymologyOpen] = useState(false);
  const [uploadOpen, setUploadOpen] = useState(false);
  const [detailsTarget, setDetailsTarget] = useState<DetailsTarget | null>(
    null,
  );
  const [deleteTarget, setDeleteTarget] = useState<InstalledDictionary | null>(
    null,
  );
  const [etymologyTarget, setEtymologyTarget] =
    useState<AvailableDictionary | null>(null);
  const [etymologyOptions, setEtymologyOptions] = useState<
    InstallOption[] | null
  >(null);
  const [etymologyLoading, setEtymologyLoading] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);

  const storeOverview = useCallback((next: DictionariesOverview) => {
    overviewVersion.current += 1;
    overviewRef.current = next;
    setOverview(next);
    setPollError(null);
  }, []);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  useLayoutEffect(() => {
    const element = rootRef.current;
    if (!element) return;
    const update = () => setWidth(element.getBoundingClientRect().width);
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, [loaded]);

  const handleFailure = useCallback(
    (error: unknown): string => {
      const failure = classifyCompanionFailure(error);
      if (failure.kind === "unauthorized") {
        onTokenRejected?.();
        return "";
      }
      return failure.message;
    },
    [onTokenRejected],
  );

  const loadInitial = useCallback(async (): Promise<boolean> => {
    setLoadError(null);
    try {
      const [nextOverview, list] = await Promise.all([
        api.getOverview(token),
        api.listAvailable(token),
      ]);
      if (!alive.current) return false;
      storeOverview(nextOverview);
      setAvailable(list);
      setLoaded(true);
      return true;
    } catch (error) {
      if (!alive.current) return false;
      const message = handleFailure(error);
      if (message) setLoadError(message);
      return false;
    }
  }, [api, token, handleFailure, storeOverview]);

  const reloadAvailable = useCallback(async () => {
    try {
      const list = await api.listAvailable(token);
      if (!alive.current) return;
      setAvailable(list);
    } catch (error) {
      if (!alive.current) return;
      const message = handleFailure(error);
      if (message) setRefreshError(message);
    }
  }, [api, token, handleFailure]);

  const refreshAll = useCallback(
    async (announce: boolean) => {
      if (announce) setRefreshing(true);
      setRefreshError(null);
      try {
        const next = await api.refresh(token);
        if (!alive.current) return;
        storeOverview(next);
        const list = await api.listAvailable(token);
        if (!alive.current) return;
        setAvailable(list);
      } catch (error) {
        if (!alive.current) return;
        const message = handleFailure(error);
        if (message) setRefreshError(message);
      } finally {
        if (alive.current) setRefreshing(false);
      }
    },
    [api, token, handleFailure, storeOverview],
  );

  useEffect(() => {
    void (async () => {
      if (await loadInitial()) {
        if (alive.current) await refreshAll(false);
      }
    })();
  }, [loadInitial, refreshAll, attempt]);

  const installs = overview?.installs ?? [];
  const installed = overview?.installed ?? [];
  const shouldPoll =
    loaded &&
    (installs.some(isActiveInstall) || installed.some((item) => item.indexing));

  useEffect(() => {
    if (!shouldPoll) return;
    let cancelled = false;
    const tick = async () => {
      if (document.visibilityState !== "visible") return;
      const version = overviewVersion.current;
      try {
        const next = await api.getOverview(token);
        if (cancelled || !alive.current) return;
        if (overviewVersion.current !== version) return;
        const before = new Set(
          (overviewRef.current?.installs ?? [])
            .filter(isActiveInstall)
            .map((install) => install.id),
        );
        const after = new Set(
          next.installs.filter(isActiveInstall).map((install) => install.id),
        );
        storeOverview(next);
        if ([...before].some((id) => !after.has(id))) void reloadAvailable();
      } catch (error) {
        if (cancelled || !alive.current) return;
        const message = handleFailure(error);
        if (message) setPollError(message);
      }
    };
    const timer = window.setInterval(() => void tick(), POLL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [shouldPoll, api, token, handleFailure, reloadAvailable, storeOverview]);

  const queueInstall = useCallback(
    async (id: string, etymologies: boolean): Promise<boolean> => {
      setActionError(null);
      try {
        const next = await api.install(token, id, etymologies);
        if (!alive.current) return false;
        storeOverview(next);
        return true;
      } catch (error) {
        if (!alive.current) return false;
        const message = handleFailure(error);
        if (message) setActionError(message);
        return false;
      }
    },
    [api, token, handleFailure, storeOverview],
  );

  const cancel = useCallback(
    async (id: string) => {
      setBusyId(id);
      setActionError(null);
      try {
        const next = await api.cancel(token, id);
        if (!alive.current) return;
        storeOverview(next);
      } catch (error) {
        if (!alive.current) return;
        const message = handleFailure(error);
        if (message) setActionError(message);
      } finally {
        if (alive.current) setBusyId(null);
      }
    },
    [api, token, handleFailure, storeOverview],
  );

  async function retry(install: DictionaryInstall) {
    setBusyId(install.id);
    await queueInstall(install.id, install.etymologies);
    if (alive.current) setBusyId(null);
  }

  async function updateAll(items: InstalledDictionary[]) {
    setActionError(null);
    try {
      for (const item of items) {
        if (
          (overviewRef.current?.installs ?? []).some(
            (install) => install.id === item.id,
          )
        ) {
          continue;
        }
        const next = await api.install(token, item.id, item.etymologies);
        if (!alive.current) return;
        storeOverview(next);
      }
    } catch (error) {
      if (!alive.current) return;
      const message = handleFailure(error);
      if (message) setActionError(message);
    }
  }

  async function confirmDelete(id: string) {
    setBusyId(id);
    setActionError(null);
    try {
      const next = await api.remove(token, id);
      if (!alive.current) return;
      storeOverview(next);
      setDeleteOpen(false);
    } catch (error) {
      if (!alive.current) return;
      const message = handleFailure(error);
      if (message) setActionError(message);
    } finally {
      if (alive.current) setBusyId(null);
    }
  }

  function openEtymology(entry: AvailableDictionary) {
    setActionError(null);
    setEtymologyTarget(entry);
    setEtymologyOpen(true);
    setEtymologyOptions(null);
    setEtymologyLoading(true);
    const request = ++etymologyRequest.current;
    api.getInstallOptions(token, entry.id).then(
      (options) => {
        if (!alive.current || etymologyRequest.current !== request) return;
        setEtymologyOptions(options);
        setEtymologyLoading(false);
      },
      (error: unknown) => {
        if (!alive.current || etymologyRequest.current !== request) return;
        handleFailure(error);
        setEtymologyOptions(null);
        setEtymologyLoading(false);
      },
    );
  }

  function closeEtymology() {
    etymologyRequest.current += 1;
    setEtymologyOpen(false);
    setActionError(null);
  }

  function installEntry(entry: AvailableDictionary) {
    if (entry.offersEtymologies) {
      openEtymology(entry);
    } else {
      void queueInstall(entry.id, false);
    }
  }

  async function chooseEtymology(etymologies: boolean) {
    const id = etymologyTarget?.id;
    if (!id) return;
    setBusyId(id);
    const queued = await queueInstall(id, etymologies);
    if (alive.current) {
      setBusyId(null);
      if (queued) closeEtymology();
    }
  }

  async function downloadAgain(etymologies: boolean) {
    const id = detailsTarget?.installed?.id;
    if (!id) return;
    setBusyId(id);
    const queued = await queueInstall(id, etymologies);
    if (alive.current) {
      setBusyId(null);
      if (queued) setDetailsOpen(false);
    }
  }

  function openDetails(id: string) {
    setActionError(null);
    setDetailsTarget({
      installed: installed.find((item) => item.id === id),
      entry: offered.find((entry) => entry.id === id),
    });
    setDetailsOpen(true);
  }

  function openDelete(id: string) {
    setActionError(null);
    setDeleteTarget(installed.find((item) => item.id === id) ?? null);
    setDeleteOpen(true);
  }

  async function refreshAfterUpload() {
    setTab("installed");
    setActionError(null);
    try {
      const next = await api.getOverview(token);
      if (!alive.current) return;
      storeOverview(next);
    } catch (error) {
      if (!alive.current) return;
      const message = handleFailure(error);
      if (message) setRefreshError(message);
    }
  }

  function changeSearch(next: string) {
    setSearch(next);
    setPageLimit(PAGE_SIZE);
  }

  function changeLanguage(next: string | null) {
    setLanguage(next);
    setPageLimit(PAGE_SIZE);
  }

  function changeSource(next: DictionarySource | "all") {
    setSource(next);
    setPageLimit(PAGE_SIZE);
  }

  function clearFilters() {
    setSearch("");
    setLanguage(null);
    setSource("all");
    setPageLimit(PAGE_SIZE);
  }

  const layout: Layout =
    width !== null && width < COMPACT_WIDTH ? "cards" : "table";
  const installedIds = new Set(installed.map((item) => item.id));
  const offered = available ?? [];
  const lastChecked =
    overview?.sources
      .map((status) => status.checked)
      .filter((checked) => checked !== "")
      .sort()
      .at(-1) ?? "";
  const filtered = filterAvailable(
    offered,
    { search, language, source },
    locale,
  );

  if (!loaded) {
    return (
      <div className="flex min-h-0 w-full flex-1 items-center justify-center">
        {loadError ? (
          <div className="flex flex-col items-start gap-2">
            <Text variant="error">{t("loadError")}</Text>
            <Text variant="secondary" size="sm">
              {loadError}
            </Text>
            <Button
              type="button"
              variant="secondary"
              onClick={() => setAttempt((value) => value + 1)}
            >
              {t("tryAgain")}
            </Button>
          </div>
        ) : (
          <Loader aria-label={t("loading")} size="lg" />
        )}
      </div>
    );
  }

  return (
    <div className="isolate flex min-h-0 w-full flex-1 flex-col">
      <ScrollArea className="flex-1" contentClassName="p-1" edge="gutter">
        <div
          className="mx-auto flex w-full max-w-6xl flex-col gap-6 p-0.5"
          ref={rootRef}
        >
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="flex min-w-0 flex-col gap-1">
              <Text as="h1" size="lg" variant="heading">
                {t("title")}
              </Text>
              <Text variant="secondary" size="sm">
                {t("subtitle")}
              </Text>
            </div>
            <Button
              icon={PlusIcon}
              onClick={() => setUploadOpen(true)}
              type="button"
              variant="secondary"
            >
              {t("upload.button")}
            </Button>
          </div>

          {refreshError ? (
            <Banner
              action={
                <Button
                  size="sm"
                  type="button"
                  variant="secondary"
                  onClick={() => void refreshAll(true)}
                >
                  {t("tryAgain")}
                </Button>
              }
              description={refreshError}
              icon={<WarningCircleIcon size={18} />}
              title={t("refreshError")}
              variant="error"
            />
          ) : null}
          {pollError ? (
            <Banner
              description={pollError}
              icon={<WarningCircleIcon size={18} />}
              title={t("loadError")}
              variant="error"
            />
          ) : null}
          {actionError &&
          !etymologyOpen &&
          !deleteOpen &&
          !detailsOpen &&
          !uploadOpen ? (
            <Banner
              description={actionError}
              icon={<WarningCircleIcon size={18} />}
              title={t("actionError")}
              variant="alert"
            />
          ) : null}

          {installs.length > 0 ? (
            <InProgress
              available={offered}
              busyId={busyId}
              installed={installed}
              installs={installs}
              onCancel={(id) => void cancel(id)}
              onDismiss={(id) => void cancel(id)}
              onRetry={(install) => void retry(install)}
            />
          ) : null}

          {overview?.sources
            .filter((status) => status.failed)
            .map((status) => (
              <Banner
                action={
                  <Button
                    disabled={refreshing}
                    size="sm"
                    type="button"
                    variant="secondary"
                    onClick={() => void refreshAll(true)}
                  >
                    {t("tryAgain")}
                  </Button>
                }
                description={
                  status.checked
                    ? t("status.failedFrom", {
                        source: t(`sources.${status.source}`),
                        age: formatAge(status.checked, locale),
                      })
                    : t("status.failedNever", {
                        source: t(`sources.${status.source}`),
                      })
                }
                icon={<WarningCircleIcon size={18} />}
                key={status.source}
                title={t("status.failedTitle", {
                  source: t(`sources.${status.source}`),
                })}
                variant="alert"
              />
            ))}

          <DictionariesTabs
            availableCount={offered.length}
            installedCount={installed.length}
            onChange={setTab}
            tab={tab}
          />

          {tab === "lookup" ? (
            <DictionariesLookup
              api={api}
              dictionaries={installed}
              initialDictionaryId={initialLookupDictionaryId}
              initialQuery={initialLookupQuery}
              initialTrail={initialLookupTrail}
              initialTrailIndex={initialLookupTrailIndex}
              initialWord={initialLookupWord}
              onBrowseAvailable={() => setTab("available")}
              onTokenRejected={onTokenRejected}
              token={token}
            />
          ) : tab === "installed" ? (
            <InstalledSection
              available={offered}
              busyId={busyId}
              installed={installed}
              installs={installs}
              layout={layout}
              onDelete={(id) => openDelete(id)}
              onDetails={(id) => openDetails(id)}
              onOpenAvailable={() => setTab("available")}
              onUpdate={(item) => {
                setBusyId(item.id);
                void queueInstall(item.id, item.etymologies).finally(() => {
                  if (alive.current) setBusyId(null);
                });
              }}
              onUpdateAll={(items) => void updateAll(items)}
            />
          ) : (
            <AvailableSection
              available={filtered}
              busyId={busyId}
              checked={lastChecked}
              onRefresh={() => void refreshAll(true)}
              refreshing={refreshing}
              installedIds={installedIds}
              languages={languageOptions(offered, locale)}
              layout={layout}
              onClear={clearFilters}
              onDetails={(id) => openDetails(id)}
              onInstall={installEntry}
              onLanguage={changeLanguage}
              onSearch={changeSearch}
              onShowMore={() => setPageLimit((limit) => limit + PAGE_SIZE)}
              onSource={changeSource}
              pageLimit={pageLimit}
              search={search}
              source={source}
              sources={sourceOptions(offered)}
              language={language}
            />
          )}
        </div>
      </ScrollArea>

      <EtymologyDialog
        busy={busyId === etymologyTarget?.id}
        error={actionError}
        loading={etymologyLoading}
        name={etymologyTarget ? availableName(etymologyTarget, locale) : ""}
        onChoose={(etymologies) => void chooseEtymology(etymologies)}
        onOpenChange={(next) => {
          if (!next) closeEtymology();
        }}
        open={etymologyOpen}
        options={etymologyOptions}
      />
      <DetailsDialog
        busy={busyId === detailsTarget?.installed?.id}
        entry={detailsTarget?.entry}
        error={actionError}
        installed={detailsTarget?.installed}
        onDownloadAgain={(etymologies) => void downloadAgain(etymologies)}
        onOpenChange={(next) => {
          if (!next) {
            setDetailsOpen(false);
            setActionError(null);
          }
        }}
        open={detailsOpen}
      />
      <DeleteDialog
        busy={busyId === deleteTarget?.id}
        dictionary={deleteTarget ?? undefined}
        error={actionError}
        onDelete={(id) => void confirmDelete(id)}
        onOpenChange={(next) => {
          if (!next) {
            setDeleteOpen(false);
            setActionError(null);
          }
        }}
        open={deleteOpen}
      />
      <DictionaryUploadDialog
        api={uploadApi}
        onOpenChange={(next) => {
          setUploadOpen(next);
          if (!next) setActionError(null);
        }}
        onTokenRejected={onTokenRejected}
        onUploaded={() => void refreshAfterUpload()}
        open={uploadOpen}
        token={token}
      />
    </div>
  );
}
