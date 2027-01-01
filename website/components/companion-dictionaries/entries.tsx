"use client";

import { Badge } from "@cloudflare/kumo/components/badge";
import { Button } from "@cloudflare/kumo/components/button";
import { Combobox } from "@cloudflare/kumo/components/combobox";
import { Empty } from "@cloudflare/kumo/components/empty";
import { Input } from "@cloudflare/kumo/components/input";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Select } from "@cloudflare/kumo/components/select";
import { Table } from "@cloudflare/kumo/components/table";
import { Tabs } from "@cloudflare/kumo/components/tabs";
import { Text } from "@cloudflare/kumo/components/text";
import {
  ArrowClockwiseIcon,
  BooksIcon,
  CheckCircleIcon,
  CloudArrowDownIcon,
  KeyIcon,
  MagnifyingGlassIcon,
  ShoppingCartIcon,
} from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type {
  AvailableDictionary,
  DictionaryInstall,
  DictionarySource,
  InstalledDictionary,
} from "@/lib/companion";
import {
  availableName,
  formatBytes,
  formatCount,
  formatAge,
  formatDataVersion,
  formatDate,
  formatPrice,
  installedName,
  isPaid,
  languageName,
} from "@/lib/companion-dictionaries";

export type Layout = "table" | "cards";
export type Tab = "lookup" | "installed" | "purchased" | "available";

const PAGE_SIZE = 20;
const CHECKING_DELAY_MS = 400;

/**
 * Shows that the Dictionary sources are being checked, in place of `children`.
 * A check that ends at once keeps `children`, so nothing flashes.
 */
function CheckingStatus({
  refreshing,
  children,
}: {
  refreshing: boolean;
  children: ReactNode;
}) {
  return refreshing ? <Checking>{children}</Checking> : children;
}

function Checking({ children }: { children: ReactNode }) {
  const t = useTranslations("companion.dictionaries");
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    const timer = window.setTimeout(() => setVisible(true), CHECKING_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, []);

  if (!visible) return children;

  return (
    <div
      aria-label={t("checkingForUpdates")}
      className="flex items-center gap-2 text-sm text-kumo-subtle"
      role="status"
    >
      <span aria-hidden className="flex h-lh items-center">
        <Loader aria-label={t("loading")} size="sm" />
      </span>
      <span>{t("checkingForUpdates")}</span>
    </div>
  );
}

export function DictionariesTabs({
  tab,
  installedCount,
  purchasedCount,
  availableCount,
  onChange,
}: {
  tab: Tab;
  installedCount: number;
  /** Null when the purchases could not be loaded. */
  purchasedCount: number | null;
  availableCount: number;
  onChange: (tab: Tab) => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const tabsRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const selected = tabsRef.current?.querySelector<HTMLElement>(
      '[data-kumo-part="tab"][aria-selected="true"]',
    );
    selected?.scrollIntoView({
      behavior: "smooth",
      block: "nearest",
      inline: "nearest",
    });
  }, [tab]);

  return (
    <div className="min-w-0" ref={tabsRef}>
      <Tabs
        className="px-1 pt-1"
        listClassName="px-1 pt-1"
        onValueChange={(next) => onChange(next as Tab)}
        tabs={[
          {
            value: "lookup",
            label: t("lookup.tab"),
          },
          {
            value: "installed",
            label: t("installedTab", { count: installedCount }),
          },
          {
            value: "purchased",
            label:
              purchasedCount === null
                ? t("purchasedTabUnknown")
                : t("purchasedTab", { count: purchasedCount }),
          },
          {
            value: "available",
            label: t("availableTab", { count: availableCount }),
          },
        ]}
        value={tab}
        variant="underline"
      />
    </div>
  );
}

export function InstalledSection({
  installed,
  installs,
  layout,
  busyId,
  refreshing,
  needsRestoreIds,
  onUpdate,
  onUpdateAll,
  onDetails,
  onDelete,
  onOpenAvailable,
}: {
  installed: InstalledDictionary[];
  available: AvailableDictionary[];
  installs: DictionaryInstall[];
  layout: Layout;
  busyId: string | null;
  refreshing: boolean;
  needsRestoreIds: Set<string>;
  onUpdate: (item: InstalledDictionary) => void;
  onUpdateAll: (items: InstalledDictionary[]) => void;
  onDetails: (id: string) => void;
  onDelete: (id: string) => void;
  onOpenAvailable: () => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const universal = t("universal");

  function updateOffered(item: InstalledDictionary): boolean {
    return item.updateAvailable && !needsRestoreIds.has(item.id);
  }

  const updatable = installed.filter(updateOffered);
  const hasQueueable = updatable.some(
    (item) => !installs.some((install) => install.id === item.id),
  );

  function dictionaryButton(item: InstalledDictionary) {
    return (
      <button
        className="min-w-0 break-words text-left font-medium text-kumo-default hover:underline"
        onClick={() => onDetails(item.id)}
        type="button"
      >
        {installedName(item, locale, universal)}
      </button>
    );
  }

  function badges(
    item: InstalledDictionary,
    update: boolean,
    withSource: boolean,
  ) {
    return (
      <div className="flex flex-wrap items-center gap-2">
        {withSource ? (
          <Badge variant={item.source === "manual" ? "outline" : "secondary"}>
            {item.source === "manual"
              ? t("addedManually")
              : t(`sources.${item.source}`)}
          </Badge>
        ) : null}
        {update ? (
          <Badge variant="warning">{t("updateAvailable")}</Badge>
        ) : null}
        {item.etymologies ? (
          <Badge variant="secondary">{t("withEtymologies")}</Badge>
        ) : null}
      </div>
    );
  }

  function indexing(item: InstalledDictionary) {
    const progress = item.indexing;
    if (!progress) return null;
    if (progress.total > 0) {
      return (
        <div className="flex min-w-0 flex-col gap-1">
          <Text variant="secondary" size="sm">
            {t("indexingProgress", {
              indexed: formatCount(progress.indexed, locale),
              total: formatCount(progress.total, locale),
            })}
          </Text>
          <div
            aria-valuemax={progress.total}
            aria-valuemin={0}
            aria-valuenow={progress.indexed}
            className="h-1.5 overflow-hidden rounded-full bg-kumo-fill"
            role="progressbar"
          >
            <div
              className="h-full bg-kumo-info"
              style={{
                width: `${Math.min(100, Math.round((progress.indexed / progress.total) * 100))}%`,
              }}
            />
          </div>
        </div>
      );
    }
    return (
      <Text variant="secondary" size="sm">
        {t("indexingCount", { indexed: formatCount(progress.indexed, locale) })}
      </Text>
    );
  }

  function actions(item: InstalledDictionary, update: boolean) {
    const running = installs.some((install) => install.id === item.id);
    return (
      <div className="flex flex-nowrap items-center justify-end gap-2 whitespace-nowrap">
        {update ? (
          <Button
            disabled={running || busyId === item.id}
            icon={ArrowClockwiseIcon}
            size="sm"
            type="button"
            variant="secondary"
            onClick={() => onUpdate(item)}
          >
            {t("update")}
          </Button>
        ) : null}
        <Button
          size="sm"
          type="button"
          variant="ghost"
          onClick={() => onDetails(item.id)}
        >
          {t("details")}
        </Button>
        <Button
          disabled={running || busyId === item.id}
          size="sm"
          type="button"
          variant="secondary-destructive"
          onClick={() => onDelete(item.id)}
        >
          {t("delete")}
        </Button>
      </div>
    );
  }

  function version(item: InstalledDictionary, update = updateOffered(item)) {
    const anotherVersion =
      item.version !== "" &&
      item.availableVersion !== "" &&
      item.availableVersion !== item.version;
    const data = item.version
      ? formatDataVersion(item.version, locale)
      : t("unknown");
    return (
      <div className="flex flex-col gap-1">
        <span className="text-sm text-kumo-default">
          {layout === "cards" ? t("wiktionaryDataOn", { date: data }) : data}
        </span>
        {update ? (
          <Text variant="secondary" size="sm">
            {anotherVersion
              ? t("versionTo", {
                  available: formatDataVersion(item.availableVersion, locale),
                })
              : item.availableFileDate
                ? t("improvedFileFrom", {
                    date: formatDate(item.availableFileDate, locale),
                  })
                : t("improvedFileAvailable")}
          </Text>
        ) : null}
      </div>
    );
  }

  return (
    <section className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-baseline gap-2">
          <Text as="h2" size="lg" variant="heading">
            {t("installedTitle")}
          </Text>
          <CheckingStatus refreshing={refreshing}>
            <Text variant="secondary" size="sm">
              {t("installedCount", { count: installed.length })}
            </Text>
          </CheckingStatus>
        </div>
        {updatable.length > 0 ? (
          <Button
            disabled={!hasQueueable}
            icon={ArrowClockwiseIcon}
            type="button"
            variant="secondary"
            onClick={() => onUpdateAll(updatable)}
          >
            {t("updateAll", { count: updatable.length })}
          </Button>
        ) : null}
      </div>
      {installed.length === 0 ? (
        <Empty
          contents={
            <Button type="button" variant="primary" onClick={onOpenAvailable}>
              {t("browseAvailable")}
            </Button>
          }
          description={t("emptyDescription")}
          icon={<BooksIcon size={40} />}
          size="sm"
          title={t("emptyTitle")}
        />
      ) : layout === "cards" ? (
        <ul className="flex flex-col gap-3">
          {installed.map((item) => {
            const update = updateOffered(item);
            return (
              <li
                className="flex flex-col gap-3 rounded-lg border border-kumo-line bg-kumo-base p-4"
                key={item.id}
              >
                <div className="flex flex-col gap-1.5">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="flex min-w-0 flex-col gap-1">
                      {dictionaryButton(item)}
                      {version(item, update)}
                    </div>
                    {badges(item, update, true)}
                  </div>
                  <Text variant="secondary" size="sm">
                    {item.sizeBytes > 0
                      ? t("installedSize", {
                          size: formatBytes(item.sizeBytes),
                        })
                      : t("sizeUnknown")}
                  </Text>
                  {indexing(item)}
                </div>
                {actions(item, update)}
              </li>
            );
          })}
        </ul>
      ) : (
        <div className="overflow-x-auto rounded-xl border border-kumo-line bg-kumo-base">
          <Table className="min-w-[720px]">
            <Table.Header variant="compact">
              <Table.Row>
                <Table.Head>{t("dictionaryColumn")}</Table.Head>
                <Table.Head>{t("sourceColumn")}</Table.Head>
                <Table.Head>{t("wiktionaryData")}</Table.Head>
                <Table.Head>{t("sizeColumn")}</Table.Head>
                <Table.Head className="text-right">
                  {t("actionsColumn")}
                </Table.Head>
              </Table.Row>
            </Table.Header>
            <Table.Body>
              {installed.map((item) => {
                const update = updateOffered(item);
                return (
                  <Table.Row key={item.id}>
                    <Table.Cell>
                      <div className="flex min-w-0 flex-col gap-2">
                        {dictionaryButton(item)}
                        {badges(item, update, false)}
                        {indexing(item)}
                      </div>
                    </Table.Cell>
                    <Table.Cell>
                      <Badge
                        variant={
                          item.source === "manual" ? "outline" : "secondary"
                        }
                      >
                        {item.source === "manual"
                          ? t("addedManually")
                          : t(`sources.${item.source}`)}
                      </Badge>
                    </Table.Cell>
                    <Table.Cell>{version(item, update)}</Table.Cell>
                    <Table.Cell className="whitespace-nowrap">
                      {item.sizeBytes > 0 ? formatBytes(item.sizeBytes) : ""}
                    </Table.Cell>
                    <Table.Cell>{actions(item, update)}</Table.Cell>
                  </Table.Row>
                );
              })}
            </Table.Body>
          </Table>
        </div>
      )}
    </section>
  );
}

export function AvailableSection({
  available,
  catalogueEmpty,
  installedIds,
  purchasedIds,
  purchasesUnknown,
  needsRestoreIds,
  pendingIds,
  fromLanguages,
  toLanguages,
  sources,
  search,
  from,
  to,
  source,
  pageLimit,
  layout,
  busyId,
  checked,
  refreshing,
  onRefresh,
  onSearch,
  onFrom,
  onTo,
  onSource,
  onClear,
  onShowMore,
  onInstall,
  onDetails,
  onBuy,
  onRestore,
  onShowPayment,
}: {
  /** Filtered and in display order. */
  available: AvailableDictionary[];
  /** No source has listed a dictionary yet, so no filter can match. */
  catalogueEmpty: boolean;
  installedIds: Set<string>;
  purchasedIds: Set<string>;
  /** A paid dictionary may be owned already, so none can be bought. */
  purchasesUnknown: boolean;
  needsRestoreIds: Set<string>;
  pendingIds: Set<string>;
  fromLanguages: string[];
  toLanguages: string[];
  sources: DictionarySource[];
  search: string;
  from: string | null;
  to: string | null;
  source: DictionarySource | "all";
  pageLimit: number;
  layout: Layout;
  busyId: string | null;
  /** RFC 3339 time of the last successful source check. */
  checked: string;
  refreshing: boolean;
  onRefresh: () => void;
  onSearch: (value: string) => void;
  onFrom: (value: string | null) => void;
  onTo: (value: string | null) => void;
  onSource: (value: DictionarySource | "all") => void;
  onClear: () => void;
  onShowMore: () => void;
  onInstall: (entry: AvailableDictionary) => void;
  onDetails: (id: string) => void;
  onBuy: (entry: AvailableDictionary) => void;
  onRestore: () => void;
  onShowPayment: (id: string) => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const universal = t("universal");
  const shown = available.slice(0, pageLimit);
  const showSourceFilter = sources.length > 1;

  function dictionaryButton(entry: AvailableDictionary) {
    return (
      <button
        className="min-w-0 break-words text-left font-medium text-kumo-default hover:underline"
        onClick={() => onDetails(entry.id)}
        type="button"
      >
        {availableName(entry, locale, universal)}
      </button>
    );
  }

  function kindLabel(entry: AvailableDictionary) {
    return t(`dictionaryKinds.${entry.kind}`);
  }

  function priceLabel(entry: AvailableDictionary) {
    if (purchasedIds.has(entry.id)) {
      return <Badge variant="success">{t("purchasedBadge")}</Badge>;
    }
    if (needsRestoreIds.has(entry.id)) {
      return <Badge variant="warning">{t("needsRestoring")}</Badge>;
    }
    if (pendingIds.has(entry.id)) {
      return <Badge variant="warning">{t("waitingForPayment")}</Badge>;
    }
    if (!isPaid(entry)) {
      return <Badge variant="secondary">{t("free")}</Badge>;
    }
    if (entry.price) {
      return (
        <span className="font-medium text-kumo-default">
          {formatPrice(entry.price, locale)}
        </span>
      );
    }
    return null;
  }

  function actions(entry: AvailableDictionary) {
    let action: ReactNode;
    if (installedIds.has(entry.id)) {
      action = (
        <Badge icon={CheckCircleIcon} variant="success">
          {t("installedMarker")}
        </Badge>
      );
    } else if (needsRestoreIds.has(entry.id)) {
      action = (
        <Button
          icon={KeyIcon}
          type="button"
          variant="secondary"
          onClick={onRestore}
        >
          {t("restore")}
        </Button>
      );
    } else if (pendingIds.has(entry.id)) {
      action = (
        <Button
          type="button"
          variant="secondary"
          onClick={() => onShowPayment(entry.id)}
        >
          {t("showPayment")}
        </Button>
      );
    } else if (purchasedIds.has(entry.id) || !isPaid(entry)) {
      action = (
        <Button
          disabled={busyId === entry.id}
          icon={CloudArrowDownIcon}
          type="button"
          variant="secondary"
          onClick={() => onInstall(entry)}
        >
          {t("install")}
        </Button>
      );
    } else if (entry.price) {
      action = purchasesUnknown ? null : (
        <Button
          icon={ShoppingCartIcon}
          type="button"
          variant="secondary"
          onClick={() => onBuy(entry)}
        >
          {t("buy")}
        </Button>
      );
    } else {
      action = (
        <Text variant="secondary" size="sm">
          {t("priceNotAvailable")}
        </Text>
      );
    }
    return (
      <div className="flex flex-wrap items-center justify-end gap-2">
        {action}
        <Button
          type="button"
          variant="ghost"
          onClick={() => onDetails(entry.id)}
        >
          {t("details")}
        </Button>
      </div>
    );
  }

  function meta(entry: AvailableDictionary) {
    return [
      t("headwordsCount", { count: formatCount(entry.headwords, locale) }),
      entry.released
        ? t("wiktionaryDataOn", { date: formatDate(entry.released, locale) })
        : "",
    ]
      .filter((part) => part !== "")
      .join(" · ");
  }

  const fromPlaceholder =
    layout === "cards" ? t("fromFilter") : t("fromAnyLanguage");
  const toPlaceholder = layout === "cards" ? t("toFilter") : t("toAnyLanguage");

  return (
    <section className="flex flex-col gap-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 flex-col gap-1">
          <Text as="h2" size="lg" variant="heading">
            {t("availableTitle")}
          </Text>
          <CheckingStatus refreshing={refreshing}>
            {checked ? (
              <Text variant="secondary" size="sm">
                {t("catalogueUpdated", { age: formatAge(checked, locale) })}
              </Text>
            ) : null}
          </CheckingStatus>
        </div>
        <Button
          disabled={refreshing}
          icon={ArrowClockwiseIcon}
          size="sm"
          type="button"
          variant="ghost"
          onClick={onRefresh}
        >
          {t("refresh")}
        </Button>
      </div>
      {layout === "cards" ? (
        <div className="flex flex-col gap-2">
          <SearchField value={search} onChange={onSearch} />
          <div className="grid grid-cols-2 gap-2">
            <LanguageFilter
              ariaLabel={t("fromFilterLabel")}
              languages={fromLanguages}
              placeholder={fromPlaceholder}
              value={from}
              onChange={onFrom}
            />
            <LanguageFilter
              ariaLabel={t("toFilterLabel")}
              languages={toLanguages}
              placeholder={toPlaceholder}
              value={to}
              onChange={onTo}
            />
          </div>
          {showSourceFilter ? (
            <SourceFilter
              sources={sources}
              value={source}
              onChange={onSource}
            />
          ) : null}
        </div>
      ) : (
        <div
          className={`grid gap-2 ${showSourceFilter ? "grid-cols-[minmax(0,1fr)_12rem_12rem_14rem]" : "grid-cols-[minmax(0,1fr)_12rem_12rem]"}`}
        >
          <SearchField value={search} onChange={onSearch} />
          <LanguageFilter
            ariaLabel={t("fromFilterLabel")}
            languages={fromLanguages}
            placeholder={fromPlaceholder}
            value={from}
            onChange={onFrom}
          />
          <LanguageFilter
            ariaLabel={t("toFilterLabel")}
            languages={toLanguages}
            placeholder={toPlaceholder}
            value={to}
            onChange={onTo}
          />
          {showSourceFilter ? (
            <SourceFilter
              sources={sources}
              value={source}
              onChange={onSource}
            />
          ) : null}
        </div>
      )}
      {catalogueEmpty ? null : (
        <Text variant="secondary" size="sm">
          {t("showing", { shown: shown.length, total: available.length })}
        </Text>
      )}
      {catalogueEmpty ? (
        refreshing ? (
          <div className="flex justify-center p-8">
            <Loader aria-label={t("loading")} size="lg" />
          </div>
        ) : (
          <Empty
            description={t("notLoadedDescription")}
            icon={<BooksIcon size={40} />}
            size="sm"
            title={t("notLoadedTitle")}
          />
        )
      ) : available.length === 0 ? (
        <Empty
          contents={
            <Button type="button" variant="secondary" onClick={onClear}>
              {t("clearFilters")}
            </Button>
          }
          description={t("noMatchesDescription")}
          icon={<MagnifyingGlassIcon size={40} />}
          size="sm"
          title={t("noMatchesTitle")}
        />
      ) : layout === "cards" ? (
        <ul className="flex flex-col gap-3">
          {shown.map((entry) => (
            <li
              className="flex flex-col gap-3 rounded-lg border border-kumo-line bg-kumo-base p-4"
              key={entry.id}
            >
              <div className="flex flex-col items-start gap-1">
                <div className="flex w-full items-start justify-between gap-2">
                  {dictionaryButton(entry)}
                  <div className="shrink-0 text-sm">{priceLabel(entry)}</div>
                </div>
                <Text variant="secondary" size="sm">
                  {kindLabel(entry)} · {meta(entry)}
                </Text>
                <Badge variant={entry.source === "manual" ? "outline" : "info"}>
                  {t(`sources.${entry.source}`)}
                </Badge>
              </div>
              {actions(entry)}
            </li>
          ))}
        </ul>
      ) : (
        <div className="overflow-x-auto rounded-xl border border-kumo-line bg-kumo-base">
          <Table className="min-w-[840px]">
            <Table.Header variant="compact">
              <Table.Row>
                <Table.Head>{t("dictionaryColumn")}</Table.Head>
                <Table.Head>{t("typeColumn")}</Table.Head>
                <Table.Head>{t("sourceColumn")}</Table.Head>
                <Table.Head>{t("headwordsColumn")}</Table.Head>
                <Table.Head>{t("wiktionaryData")}</Table.Head>
                <Table.Head>{t("priceColumn")}</Table.Head>
                <Table.Head className="text-right">
                  {t("actionsColumn")}
                </Table.Head>
              </Table.Row>
            </Table.Header>
            <Table.Body>
              {shown.map((entry) => (
                <Table.Row key={entry.id}>
                  <Table.Cell>
                    <div className="max-w-[18rem] break-words">
                      {dictionaryButton(entry)}
                    </div>
                  </Table.Cell>
                  <Table.Cell className="whitespace-nowrap">
                    {kindLabel(entry)}
                  </Table.Cell>
                  <Table.Cell>
                    <Badge
                      variant={entry.source === "manual" ? "outline" : "info"}
                    >
                      {t(`sources.${entry.source}`)}
                    </Badge>
                  </Table.Cell>
                  <Table.Cell className="whitespace-nowrap">
                    {formatCount(entry.headwords, locale)}
                  </Table.Cell>
                  <Table.Cell className="whitespace-nowrap">
                    {entry.released ? formatDate(entry.released, locale) : ""}
                  </Table.Cell>
                  <Table.Cell className="whitespace-nowrap">
                    {priceLabel(entry)}
                  </Table.Cell>
                  <Table.Cell>{actions(entry)}</Table.Cell>
                </Table.Row>
              ))}
            </Table.Body>
          </Table>
        </div>
      )}
      {shown.length < available.length ? (
        <Button
          className="self-start"
          type="button"
          variant="secondary"
          onClick={onShowMore}
        >
          {t("showMore", {
            count: Math.min(PAGE_SIZE, available.length - shown.length),
          })}
        </Button>
      ) : null}
    </section>
  );
}

function SearchField({
  value,
  onChange,
}: {
  value: string;
  onChange: (value: string) => void;
}) {
  const t = useTranslations("companion.dictionaries");
  return (
    <div className="relative w-full">
      <MagnifyingGlassIcon
        aria-hidden
        className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-kumo-subtle"
        size={16}
      />
      <Input
        aria-label={t("searchLabel")}
        className="w-full pl-9"
        onChange={(event) => onChange(event.target.value)}
        placeholder={t("searchLabel")}
        value={value}
      />
    </div>
  );
}

function LanguageFilter({
  languages,
  value,
  placeholder,
  ariaLabel,
  onChange,
}: {
  languages: string[];
  value: string | null;
  placeholder: string;
  ariaLabel: string;
  onChange: (value: string | null) => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  return (
    <Combobox
      autoHighlight
      items={languages}
      itemToStringLabel={(code) =>
        typeof code === "string" ? languageName(code, locale) : ""
      }
      onValueChange={(next) => onChange(typeof next === "string" ? next : null)}
      value={value}
    >
      <Combobox.TriggerInput
        aria-label={ariaLabel}
        className="w-full"
        clearLabel={t("clearLanguageFilter")}
        onClick={(event) => event.currentTarget.select()}
        placeholder={placeholder}
        showOptionsLabel={t("showLanguages")}
      />
      <Combobox.Content>
        <Combobox.Empty>{t("noLanguages")}</Combobox.Empty>
        <Combobox.List>
          {(code: string) => (
            <Combobox.Item key={code} value={code}>
              {languageName(code, locale)}
            </Combobox.Item>
          )}
        </Combobox.List>
      </Combobox.Content>
    </Combobox>
  );
}

function SourceFilter({
  sources,
  value,
  onChange,
}: {
  sources: DictionarySource[];
  value: DictionarySource | "all";
  onChange: (value: DictionarySource | "all") => void;
}) {
  const t = useTranslations("companion.dictionaries");
  return (
    <Select
      aria-label={t("sourceFilter")}
      className="w-full"
      onValueChange={(next) => {
        if (typeof next === "string") {
          onChange(next === "all" ? "all" : (next as DictionarySource));
        }
      }}
      placeholder={t("allSources")}
      renderValue={(selected) =>
        selected && selected !== "all"
          ? t(`sources.${selected as DictionarySource}`)
          : t("allSources")
      }
      value={value}
    >
      <Select.Option value="all">{t("allSources")}</Select.Option>
      {sources.map((source) => (
        <Select.Option key={source} value={source}>
          {t(`sources.${source}`)}
        </Select.Option>
      ))}
    </Select>
  );
}
