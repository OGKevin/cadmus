"use client";

import { Badge } from "@cloudflare/kumo/components/badge";
import { Button } from "@cloudflare/kumo/components/button";
import { Combobox } from "@cloudflare/kumo/components/combobox";
import { Empty } from "@cloudflare/kumo/components/empty";
import { Input } from "@cloudflare/kumo/components/input";
import { Select } from "@cloudflare/kumo/components/select";
import { Table } from "@cloudflare/kumo/components/table";
import { Tabs } from "@cloudflare/kumo/components/tabs";
import { Text } from "@cloudflare/kumo/components/text";
import {
  ArrowClockwiseIcon,
  BooksIcon,
  CheckCircleIcon,
  CloudArrowDownIcon,
  MagnifyingGlassIcon,
} from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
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
  formatDate,
  installedName,
  languageName,
  sortAvailable,
} from "@/lib/companion-dictionaries";

export type Layout = "table" | "cards";
export type Tab = "lookup" | "installed" | "available";

const PAGE_SIZE = 20;

export function DictionariesTabs({
  tab,
  installedCount,
  availableCount,
  onChange,
}: {
  tab: Tab;
  installedCount: number;
  availableCount: number;
  onChange: (tab: Tab) => void;
}) {
  const t = useTranslations("companion.dictionaries");
  return (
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
          value: "available",
          label: t("availableTab", { count: availableCount }),
        },
      ]}
      value={tab}
      variant="underline"
    />
  );
}

export function InstalledSection({
  installed,
  available,
  installs,
  layout,
  busyId,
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
  onUpdate: (item: InstalledDictionary) => void;
  onUpdateAll: (items: InstalledDictionary[]) => void;
  onDetails: (id: string) => void;
  onDelete: (id: string) => void;
  onOpenAvailable: () => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const versions = new Map(
    available
      .filter((entry) => entry.version)
      .map((entry) => [entry.id, entry.version]),
  );
  const updateVersion = (item: InstalledDictionary): string => {
    if (item.availableVersion) return item.availableVersion;
    const version = versions.get(item.id);
    return version && version !== item.version ? version : "";
  };
  const updatable = installed.filter((item) => updateVersion(item) !== "");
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
        {installedName(item, locale)}
      </button>
    );
  }

  function badges(
    item: InstalledDictionary,
    update: string,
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

  function actions(item: InstalledDictionary, update: string) {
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

  function version(item: InstalledDictionary, update: string) {
    return (
      <div className="flex flex-col gap-1">
        <span className="text-sm text-kumo-default">
          {item.version || t("unknown")}
        </span>
        {update ? (
          <Text variant="secondary" size="sm">
            {t("versionTo", { available: update })}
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
          <Text variant="secondary" size="sm">
            {t("installedCount", { count: installed.length })}
          </Text>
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
            const update = updateVersion(item);
            return (
              <li
                className="flex flex-col gap-3 rounded-lg border border-kumo-line bg-kumo-base p-4"
                key={item.id}
              >
                <div className="flex flex-col gap-1.5">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="flex min-w-0 flex-col gap-1">
                      {dictionaryButton(item)}
                      {update ? version(item, update) : null}
                    </div>
                    {badges(item, update, true)}
                  </div>
                  <Text variant="secondary" size="sm">
                    {item.sizeBytes > 0
                      ? t("sizeOnEReader", {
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
                <Table.Head>{t("versionColumn")}</Table.Head>
                <Table.Head>{t("sizeColumn")}</Table.Head>
                <Table.Head className="text-right">
                  {t("actionsColumn")}
                </Table.Head>
              </Table.Row>
            </Table.Header>
            <Table.Body>
              {installed.map((item) => {
                const update = updateVersion(item);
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
  installedIds,
  languages,
  sources,
  search,
  language,
  source,
  pageLimit,
  layout,
  busyId,
  checked,
  refreshing,
  onRefresh,
  onSearch,
  onLanguage,
  onSource,
  onClear,
  onShowMore,
  onInstall,
  onDetails,
}: {
  available: AvailableDictionary[];
  installedIds: Set<string>;
  languages: string[];
  sources: DictionarySource[];
  search: string;
  language: string | null;
  source: DictionarySource | "all";
  pageLimit: number;
  layout: Layout;
  busyId: string | null;
  /** RFC 3339 time of the last successful source check. */
  checked: string;
  refreshing: boolean;
  onRefresh: () => void;
  onSearch: (value: string) => void;
  onLanguage: (value: string | null) => void;
  onSource: (value: DictionarySource | "all") => void;
  onClear: () => void;
  onShowMore: () => void;
  onInstall: (entry: AvailableDictionary) => void;
  onDetails: (id: string) => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const sorted = sortAvailable(available, locale);
  const shown = sorted.slice(0, pageLimit);
  const showSourceFilter = sources.length > 1;

  function dictionaryButton(entry: AvailableDictionary) {
    return (
      <button
        className="min-w-0 break-words text-left font-medium text-kumo-default hover:underline"
        onClick={() => onDetails(entry.id)}
        type="button"
      >
        {availableName(entry, locale)}
      </button>
    );
  }

  function actions(entry: AvailableDictionary) {
    return (
      <div className="flex flex-wrap items-center justify-end gap-2">
        {installedIds.has(entry.id) ? (
          <Badge icon={CheckCircleIcon} variant="success">
            {t("installedMarker")}
          </Badge>
        ) : (
          <Button
            disabled={busyId === entry.id}
            icon={CloudArrowDownIcon}
            type="button"
            variant="secondary"
            onClick={() => onInstall(entry)}
          >
            {t("install")}
          </Button>
        )}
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
        ? t("releasedOn", { date: formatDate(entry.released, locale) })
        : "",
    ]
      .filter((part) => part !== "")
      .join(" · ");
  }

  return (
    <section className="flex flex-col gap-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 flex-col gap-1">
          <Text as="h2" size="lg" variant="heading">
            {t("availableTitle")}
          </Text>
          {checked ? (
            <Text variant="secondary" size="sm">
              {t("catalogueUpdated", { age: formatAge(checked, locale) })}
            </Text>
          ) : null}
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
          {showSourceFilter ? (
            <div className="grid grid-cols-2 gap-2">
              <LanguageFilter
                languages={languages}
                value={language}
                onChange={onLanguage}
              />
              <SourceFilter
                sources={sources}
                value={source}
                onChange={onSource}
              />
            </div>
          ) : (
            <LanguageFilter
              languages={languages}
              value={language}
              onChange={onLanguage}
            />
          )}
        </div>
      ) : (
        <div
          className={`grid gap-2 ${showSourceFilter ? "sm:grid-cols-[minmax(0,1fr)_12rem_12rem]" : "sm:grid-cols-[minmax(0,1fr)_12rem]"}`}
        >
          <SearchField value={search} onChange={onSearch} />
          <LanguageFilter
            languages={languages}
            value={language}
            onChange={onLanguage}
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
      <Text variant="secondary" size="sm">
        {t("showing", { shown: shown.length, total: sorted.length })}
      </Text>
      {sorted.length === 0 ? (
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
              <div className="flex flex-col gap-1.5">
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0 break-words">
                    {dictionaryButton(entry)}
                  </div>
                  <Badge
                    variant={entry.source === "manual" ? "outline" : "info"}
                  >
                    {t(`sources.${entry.source}`)}
                  </Badge>
                </div>
                <Text variant="secondary" size="sm">
                  {meta(entry)}
                </Text>
              </div>
              {actions(entry)}
            </li>
          ))}
        </ul>
      ) : (
        <div className="overflow-x-auto rounded-xl border border-kumo-line bg-kumo-base">
          <Table className="min-w-[720px]">
            <Table.Header variant="compact">
              <Table.Row>
                <Table.Head>{t("dictionaryColumn")}</Table.Head>
                <Table.Head>{t("sourceColumn")}</Table.Head>
                <Table.Head>{t("headwordsColumn")}</Table.Head>
                <Table.Head>{t("releasedColumn")}</Table.Head>
                <Table.Head className="text-right">
                  {t("actionsColumn")}
                </Table.Head>
              </Table.Row>
            </Table.Header>
            <Table.Body>
              {shown.map((entry) => (
                <Table.Row key={entry.id}>
                  <Table.Cell>
                    <div className="max-w-[24rem] break-words">
                      {dictionaryButton(entry)}
                    </div>
                  </Table.Cell>
                  <Table.Cell>
                    <Badge
                      variant={entry.source === "manual" ? "outline" : "info"}
                    >
                      {t(`sources.${entry.source}`)}
                    </Badge>
                  </Table.Cell>
                  <Table.Cell>
                    {formatCount(entry.headwords, locale)}
                  </Table.Cell>
                  <Table.Cell>
                    {entry.released ? formatDate(entry.released, locale) : ""}
                  </Table.Cell>
                  <Table.Cell>{actions(entry)}</Table.Cell>
                </Table.Row>
              ))}
            </Table.Body>
          </Table>
        </div>
      )}
      {shown.length < sorted.length ? (
        <Button
          className="self-start"
          type="button"
          variant="secondary"
          onClick={onShowMore}
        >
          {t("showMore", {
            count: Math.min(PAGE_SIZE, sorted.length - shown.length),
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
  onChange,
}: {
  languages: string[];
  value: string | null;
  onChange: (value: string | null) => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  return (
    <Combobox
      itemToStringLabel={(code) =>
        typeof code === "string" ? languageName(code, locale) : ""
      }
      items={languages}
      onValueChange={(next) => onChange(typeof next === "string" ? next : null)}
      value={value}
    >
      <Combobox.TriggerInput
        aria-label={t("languageFilter")}
        className="w-full"
        clearLabel={t("clearLanguageFilter")}
        placeholder={t("allLanguages")}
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
