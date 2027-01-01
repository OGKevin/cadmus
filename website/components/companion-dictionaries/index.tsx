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
  useMemo,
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
  dictionaryName,
  filterAvailable,
  formatAge,
  fromOptions,
  sourceOptions,
  toOptions,
} from "@/lib/companion-dictionaries";
import {
  type CompanionPurchasesApi,
  type PurchasedDictionary,
  type PurchaseStatus,
} from "@/lib/companion-reader-dict";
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
import {
  EMPTY_PURCHASES,
  LicenseRejectedBanner,
  PendingPurchases,
  PurchaseDialog,
  RemovePurchaseDialog,
  RestoreDialog,
  usePurchases,
} from "./purchases";
import { PurchasedSection } from "./purchased";
import { DictionaryUploadDialog, type CompanionUploadApi } from "./upload";
import { useAnswerOrder } from "./use-answer-order";

export type { CompanionDictionariesApi } from "./api";

const POLL_MS = 1000;
const PAGE_SIZE = 20;
const COMPACT_WIDTH = 768;

export type CompanionDictionariesProps = {
  token: string;
  api?: CompanionDictionariesApi;
  purchasesApi?: CompanionPurchasesApi;
  uploadApi?: CompanionUploadApi;
  onTokenRejected?: () => void;
  initialTab?: Tab;
  initialSearch?: string;
  initialFrom?: string | null;
  initialTo?: string | null;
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

type PurchaseTarget = {
  id: string;
  name: string;
  kind: AvailableDictionary["kind"];
  price: NonNullable<AvailableDictionary["price"]> | null;
};

export function CompanionDictionaries({
  token,
  api = liveDictionariesApi,
  purchasesApi,
  uploadApi,
  onTokenRejected,
  initialTab = "installed",
  initialSearch = "",
  initialFrom = null,
  initialTo = null,
  initialSource = "all",
  initialLookupQuery = "",
  initialLookupWord = null,
  initialLookupDictionaryId = "all",
  initialLookupTrail,
  initialLookupTrailIndex,
}: CompanionDictionariesProps) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const universal = t("universal");
  const alive = useRef(true);
  const rootRef = useRef<HTMLDivElement>(null);
  const overviewRef = useRef<DictionariesOverview | null>(null);
  const overviewAnswers = useAnswerOrder();
  const etymologyRequest = useRef(0);
  const previousStatuses = useRef<Map<string, PurchaseStatus> | null>(null);

  const {
    purchases: livePurchases,
    restoreBaseline,
    error: purchasesError,
    startPurchase,
    startRestore,
    removePurchase,
    reload: reloadPurchases,
  } = usePurchases({
    token,
    api: purchasesApi,
    onTokenRejected,
  });
  const purchases = livePurchases ?? EMPTY_PURCHASES;
  const purchasesUnknown =
    livePurchases === null &&
    purchasesError !== null &&
    purchasesError !== "unauthorized";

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
  const [from, setFrom] = useState<string | null>(initialFrom);
  const [to, setTo] = useState<string | null>(initialTo);
  const [source, setSource] = useState<DictionarySource | "all">(initialSource);
  const [pageLimit, setPageLimit] = useState(PAGE_SIZE);
  const [width, setWidth] = useState<number | null>(null);
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [etymologyOpen, setEtymologyOpen] = useState(false);
  const [uploadOpen, setUploadOpen] = useState(false);
  const [purchaseOpen, setPurchaseOpen] = useState(false);
  const [restoreOpen, setRestoreOpen] = useState(false);
  const [purchaseOpening, setPurchaseOpening] = useState(0);
  const [restoreOpening, setRestoreOpening] = useState(0);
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
  const [purchaseTarget, setPurchaseTarget] = useState<PurchaseTarget | null>(
    null,
  );
  const [removeTarget, setRemoveTarget] = useState<{
    id: string;
    name: string;
  } | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const storeOverview = useCallback((next: DictionariesOverview) => {
    overviewRef.current = next;
    setOverview(next);
    setPollError(null);
  }, []);

  const storeActionOverview = useCallback(
    (next: DictionariesOverview) => {
      overviewAnswers.accept(overviewAnswers.begin());
      storeOverview(next);
    },
    [overviewAnswers, storeOverview],
  );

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
    const read = overviewAnswers.begin();
    try {
      const [nextOverview, list] = await Promise.all([
        api.getOverview(token),
        api.listAvailable(token),
        reloadPurchases(),
      ]);
      if (!alive.current) return false;
      if (overviewAnswers.accept(read)) storeOverview(nextOverview);
      setAvailable(list);
      setLoaded(true);
      return true;
    } catch (error) {
      if (!alive.current) return false;
      const message = handleFailure(error);
      if (message) setLoadError(message);
      return false;
    }
  }, [
    api,
    token,
    handleFailure,
    storeOverview,
    reloadPurchases,
    overviewAnswers,
  ]);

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

  const reloadOverview = useCallback(async () => {
    const read = overviewAnswers.begin();
    try {
      const next = await api.getOverview(token);
      if (!alive.current || !overviewAnswers.accept(read)) return;
      storeOverview(next);
    } catch (error) {
      if (!alive.current || overviewAnswers.outdated(read)) return;
      const message = handleFailure(error);
      if (message) setRefreshError(message);
    }
  }, [api, token, handleFailure, storeOverview, overviewAnswers]);

  const refreshAll = useCallback(
    async (onlyIfDue: boolean) => {
      setRefreshing(true);
      setRefreshError(null);
      try {
        const next = await api.refresh(token, onlyIfDue);
        if (!alive.current) return;
        storeActionOverview(next);
        const list = await api.listAvailable(token);
        if (!alive.current) return;
        setAvailable(list);
      } catch (error) {
        if (!alive.current) return;
        const message = handleFailure(error);
        if (message) setRefreshError(message);
      } finally {
        if (alive.current) {
          setRefreshing(false);
          await reloadPurchases();
        }
      }
    },
    [api, token, handleFailure, storeActionOverview, reloadPurchases],
  );

  useEffect(() => {
    void (async () => {
      if (await loadInitial()) {
        if (alive.current) await refreshAll(true);
      }
    })();
  }, [loadInitial, refreshAll, attempt]);

  useEffect(() => {
    if (!livePurchases) return;
    const next = new Map<string, PurchaseStatus>(
      livePurchases.dictionaries.map((item) => [item.id, item.status] as const),
    );
    const before = previousStatuses.current;
    previousStatuses.current = next;
    if (!before) return;
    const changed = [...next].some(([id, status]) => {
      const previous = before.get(id);
      return (
        previous !== status && (status === "active" || status === "revoked")
      );
    });
    if (changed) void reloadOverview();
  }, [livePurchases, reloadOverview]);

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
      const read = overviewAnswers.begin();
      try {
        const next = await api.getOverview(token);
        if (cancelled || !alive.current || !overviewAnswers.accept(read))
          return;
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
        if (cancelled || !alive.current || overviewAnswers.outdated(read)) {
          return;
        }
        const message = handleFailure(error);
        if (message) setPollError(message);
      }
    };
    const timer = window.setInterval(() => void tick(), POLL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [
    shouldPoll,
    api,
    token,
    handleFailure,
    reloadAvailable,
    storeOverview,
    overviewAnswers,
  ]);

  const queueInstall = useCallback(
    async (id: string, etymologies: boolean): Promise<boolean> => {
      setActionError(null);
      try {
        const next = await api.install(token, id, etymologies);
        if (!alive.current) return false;
        storeActionOverview(next);
        return true;
      } catch (error) {
        if (!alive.current) return false;
        const message = handleFailure(error);
        if (message) setActionError(message);
        return false;
      }
    },
    [api, token, handleFailure, storeActionOverview, setActionError],
  );

  const cancel = useCallback(
    async (id: string) => {
      setBusyId(id);
      setActionError(null);
      try {
        const next = await api.cancel(token, id);
        if (!alive.current) return;
        storeActionOverview(next);
      } catch (error) {
        if (!alive.current) return;
        const message = handleFailure(error);
        if (message) setActionError(message);
      } finally {
        if (alive.current) setBusyId(null);
      }
    },
    [api, token, handleFailure, storeActionOverview, setBusyId, setActionError],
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
        storeActionOverview(next);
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
      storeActionOverview(next);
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
    await reloadOverview();
  }

  function changeSearch(next: string) {
    setSearch(next);
    setPageLimit(PAGE_SIZE);
  }

  function changeFrom(next: string | null) {
    setFrom(next);
    setPageLimit(PAGE_SIZE);
  }

  function changeTo(next: string | null) {
    setTo(next);
    setPageLimit(PAGE_SIZE);
  }

  function changeSource(next: DictionarySource | "all") {
    setSource(next);
    setPageLimit(PAGE_SIZE);
  }

  function clearFilters() {
    setSearch("");
    setFrom(null);
    setTo(null);
    setSource("all");
    setPageLimit(PAGE_SIZE);
  }

  function browsePaid() {
    setTab("available");
    setSearch("");
    setFrom(null);
    setTo(null);
    setSource("readerDictPaid");
    setPageLimit(PAGE_SIZE);
  }

  function openBuy(entry: AvailableDictionary) {
    setActionError(null);
    setPurchaseOpening((value) => value + 1);
    setPurchaseTarget({
      id: entry.id,
      name: availableName(entry, locale, universal),
      kind: entry.kind,
      price: entry.price ?? null,
    });
    setPurchaseOpen(true);
  }

  function openShowPayment(id: string) {
    setActionError(null);
    setPurchaseOpening((value) => value + 1);
    const entry = offered.find((item) => item.id === id);
    if (entry) {
      setPurchaseTarget({
        id,
        name: availableName(entry, locale, universal),
        kind: entry.kind,
        price: entry.price ?? null,
      });
      setPurchaseOpen(true);
      return;
    }
    const pending = purchases.pending.find((item) => item.id === id);
    if (!pending) return;
    setPurchaseTarget({
      id,
      name: dictionaryName(pending, locale, universal) || id,
      kind: pending.kind,
      price: null,
    });
    setPurchaseOpen(true);
  }

  function openRestore() {
    setActionError(null);
    setRestoreOpening((value) => value + 1);
    setRestoreOpen(true);
  }

  function openRemove(dictionary: PurchasedDictionary) {
    setActionError(null);
    setRemoveTarget({
      id: dictionary.id,
      name: dictionaryName(dictionary, locale, universal) || dictionary.id,
    });
  }

  function nameOfPending(id: string) {
    const entry = offered.find((item) => item.id === id);
    if (entry) return availableName(entry, locale, universal);
    const pending = purchases.pending.find((item) => item.id === id);
    return pending ? dictionaryName(pending, locale, universal) || id : id;
  }

  function installPurchased(id: string) {
    const entry = offered.find((item) => item.id === id);
    if (entry) {
      installEntry(entry);
    } else {
      void queueInstall(id, false);
    }
  }

  const layout: Layout =
    width !== null && width < COMPACT_WIDTH ? "cards" : "table";
  const installedIds = new Set(installed.map((item) => item.id));
  const purchasedIds = new Set(
    purchases.dictionaries
      .filter((item) => item.status === "active")
      .map((item) => item.id),
  );
  const needsRestoreIds = new Set(
    purchases.dictionaries
      .filter(
        (item) => item.status === "needsRestore" && item.kind !== "monolingual",
      )
      .map((item) => item.id),
  );
  const pendingIds = new Set(purchases.pending.map((item) => item.id));
  const hasNeedsRestore = purchases.dictionaries.some(
    (item) => item.status === "needsRestore",
  );
  const bannerState = purchases.licenseRejected
    ? "rejected"
    : hasNeedsRestore
      ? "needsRestore"
      : null;
  const purchasedCount = purchasesUnknown
    ? null
    : purchases.dictionaries.length;
  const offered = available ?? [];
  const lastChecked =
    overview?.sources
      .map((status) => status.checked)
      .filter((checked) => checked !== "")
      .sort()
      .at(-1) ?? "";
  const filtered = useMemo(
    () =>
      filterAvailable(
        available ?? [],
        { search, from, to, source },
        locale,
        universal,
      ),
    [available, search, from, to, source, locale, universal],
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
                  onClick={() => void refreshAll(false)}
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
          {purchasesUnknown ? (
            <Banner
              action={
                <Button
                  size="sm"
                  type="button"
                  variant="secondary"
                  onClick={() => void reloadPurchases()}
                >
                  {t("tryAgain")}
                </Button>
              }
              icon={<WarningCircleIcon size={18} />}
              title={t("purchasesError")}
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
          !uploadOpen &&
          !purchaseOpen &&
          !restoreOpen &&
          !removeTarget ? (
            <Banner
              description={actionError}
              icon={<WarningCircleIcon size={18} />}
              title={t("actionError")}
              variant="alert"
            />
          ) : null}

          {bannerState ? (
            <LicenseRejectedBanner
              onRestore={openRestore}
              restoring={purchases.restore !== null}
              stacked={layout === "cards"}
              state={bannerState}
            />
          ) : null}

          <PendingPurchases
            nameOf={nameOfPending}
            onShowPurchase={openShowPayment}
            onShowRestore={openRestore}
            purchases={purchases}
          />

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
                    onClick={() => void refreshAll(false)}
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
            purchasedCount={purchasedCount}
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
              needsRestoreIds={needsRestoreIds}
              refreshing={refreshing}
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
          ) : tab === "purchased" ? (
            <PurchasedSection
              busyId={busyId}
              installedIds={installedIds}
              layout={layout}
              onBrowsePaid={browsePaid}
              onInstall={installPurchased}
              onRemove={openRemove}
              onRestore={openRestore}
              purchases={purchasesUnknown ? null : purchases.dictionaries}
            />
          ) : (
            <AvailableSection
              available={filtered}
              busyId={busyId}
              catalogueEmpty={offered.length === 0}
              checked={lastChecked}
              from={from}
              fromLanguages={fromOptions(offered, locale)}
              installedIds={installedIds}
              layout={layout}
              needsRestoreIds={needsRestoreIds}
              onBuy={openBuy}
              onClear={clearFilters}
              onDetails={(id) => openDetails(id)}
              onFrom={changeFrom}
              onInstall={installEntry}
              onRefresh={() => void refreshAll(false)}
              onRestore={openRestore}
              onSearch={changeSearch}
              onShowMore={() => setPageLimit((limit) => limit + PAGE_SIZE)}
              onShowPayment={openShowPayment}
              onSource={changeSource}
              onTo={changeTo}
              pageLimit={pageLimit}
              pendingIds={pendingIds}
              purchasedIds={purchasedIds}
              purchasesUnknown={purchasesUnknown}
              refreshing={refreshing}
              search={search}
              source={source}
              sources={sourceOptions(offered)}
              to={to}
              toLanguages={toOptions(offered, locale)}
            />
          )}
        </div>
      </ScrollArea>

      <EtymologyDialog
        busy={busyId === etymologyTarget?.id}
        error={actionError}
        loading={etymologyLoading}
        name={
          etymologyTarget
            ? availableName(etymologyTarget, locale, universal)
            : ""
        }
        onChoose={(etymologies) => void chooseEtymology(etymologies)}
        onOpenChange={(next) => {
          if (!next) closeEtymology();
        }}
        open={etymologyOpen}
        options={etymologyOptions}
      />
      <DetailsDialog
        activePurchasedIds={purchasedIds}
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
      <PurchaseDialog
        openingKey={purchaseOpening}
        dictionary={purchaseTarget ?? { id: "", name: "", kind: "unspecified" }}
        loadOptions={() =>
          purchaseTarget
            ? api.getInstallOptions(token, purchaseTarget.id)
            : Promise.resolve([])
        }
        onInstall={(etymologies) => {
          const target = purchaseTarget;
          if (!target) return;
          setBusyId(target.id);
          void queueInstall(target.id, etymologies).finally(() => {
            if (alive.current) setBusyId(null);
          });
        }}
        onOpenChange={(next) => {
          setPurchaseOpen(next);
          if (!next) setActionError(null);
        }}
        onRestore={openRestore}
        onStart={() =>
          purchaseTarget
            ? startPurchase(purchaseTarget.id, locale)
            : Promise.resolve(null)
        }
        open={purchaseOpen}
        price={purchaseTarget?.price ?? null}
        purchases={purchases}
      />
      <RestoreDialog
        baseline={restoreBaseline}
        installedIds={installedIds}
        openingKey={restoreOpening}
        names={(ids) =>
          ids.map((id) => {
            const dictionary = purchases.dictionaries.find(
              (item) => item.id === id,
            );
            return dictionary
              ? dictionaryName(dictionary, locale, universal) || id
              : id;
          })
        }
        onOpenChange={(next) => {
          setRestoreOpen(next);
          if (!next) setActionError(null);
        }}
        onShowPurchased={() => setTab("purchased")}
        onStart={startRestore}
        open={restoreOpen}
        purchases={purchases}
      />
      <DeleteDialog
        activePurchasedIds={purchasedIds}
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
      <RemovePurchaseDialog
        name={removeTarget?.name ?? ""}
        onOpenChange={(next) => {
          if (!next) setRemoveTarget(null);
        }}
        onRemove={async () => {
          if (!removeTarget) return null;
          return removePurchase(removeTarget.id);
        }}
        open={removeTarget !== null}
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
