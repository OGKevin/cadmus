"use client";

import { Badge } from "@cloudflare/kumo/components/badge";
import { Button } from "@cloudflare/kumo/components/button";
import { Dialog } from "@cloudflare/kumo/components/dialog";
import { Link } from "@cloudflare/kumo/components/link";
import { Radio } from "@cloudflare/kumo/components/radio";
import { Text } from "@cloudflare/kumo/components/text";
import { ArrowSquareOutIcon, WarningCircleIcon } from "@phosphor-icons/react";
import { type ReactNode, useState } from "react";
import { useLocale, useTranslations } from "next-intl";
import type {
  AvailableDictionary,
  InstallOption,
  InstalledDictionary,
} from "@/lib/companion";
import {
  availableName,
  formatBytes,
  formatCount,
  formatDataVersion,
  formatDate,
  installedName,
} from "@/lib/companion-dictionaries";
import { dictionaryPageUrl } from "@/lib/companion-reader-dict";
import { ScrollArea } from "@/components/scroll-area";

/** Centred on phone and desktop; the Companion page root owns the stacking. */
function DictionaryDialog({ children }: { children: ReactNode }) {
  return (
    <Dialog
      className="top-1/2 flex max-h-[calc(100dvh-2rem)] -translate-y-1/2 flex-col overflow-hidden p-0 sm:top-1/2"
      size="base"
    >
      <ScrollArea contentClassName="flex flex-col gap-4 p-6" edge="inside">
        {children}
      </ScrollArea>
    </Dialog>
  );
}

type EtymologyBodyProps = {
  name: string;
  options: InstallOption[] | null;
  loading: boolean;
  busy: boolean;
  error: string | null;
  onOpenChange: (open: boolean) => void;
  onChoose: (etymologies: boolean) => void;
};

function EtymologyBody({
  name,
  options,
  loading,
  busy,
  error,
  onOpenChange,
  onChoose,
}: EtymologyBodyProps) {
  const t = useTranslations("companion.dictionaries.etymology");
  const common = useTranslations("companion.dictionaries");
  const [choice, setChoice] = useState<"without" | "with">("without");
  const withoutBytes =
    options?.find((option) => !option.etymologies)?.downloadBytes ?? 0;
  const withBytes =
    options?.find((option) => option.etymologies)?.downloadBytes ?? 0;

  return (
    <>
      <Dialog.Title className="text-lg font-semibold">
        {t("title")}
      </Dialog.Title>
      <Dialog.Description className="text-sm text-kumo-subtle">
        {t("description", { name })}
      </Dialog.Description>
      <Radio.Group
        appearance="card"
        legend={t("legend")}
        onValueChange={(value) =>
          setChoice(value === "with" ? "with" : "without")
        }
        value={choice}
      >
        <Radio.Item
          description={
            withoutBytes > 0
              ? t("withoutSize", { size: formatBytes(withoutBytes) })
              : t("withoutDefault")
          }
          label={t("without")}
          value="without"
        />
        <Radio.Item
          description={
            withBytes > 0
              ? t("withSize", { size: formatBytes(withBytes) })
              : t("withUnknown")
          }
          label={t("with")}
          value="with"
        />
      </Radio.Group>
      {loading ? (
        <Text variant="secondary" size="sm">
          {t("sizesLoading")}
        </Text>
      ) : options === null ? (
        <Text variant="secondary" size="sm">
          {t("sizesUnavailable")}
        </Text>
      ) : null}
      {error ? (
        <Text variant="error" size="sm">
          {error}
        </Text>
      ) : null}
      <div className="flex flex-wrap justify-end gap-2">
        <Button
          type="button"
          variant="ghost"
          onClick={() => onOpenChange(false)}
        >
          {common("cancel")}
        </Button>
        <Button
          disabled={busy}
          type="button"
          variant="primary"
          onClick={() => onChoose(choice === "with")}
        >
          {common("install")}
        </Button>
      </div>
    </>
  );
}

export function EtymologyDialog({
  open,
  name,
  options,
  loading,
  busy,
  error,
  onOpenChange,
  onChoose,
}: EtymologyBodyProps & { open: boolean }) {
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <DictionaryDialog>
        <EtymologyBody
          busy={busy}
          error={error}
          loading={loading}
          name={name}
          onChoose={onChoose}
          onOpenChange={onOpenChange}
          options={options}
        />
      </DictionaryDialog>
    </Dialog.Root>
  );
}

type DetailsBodyProps = {
  installed?: InstalledDictionary;
  entry?: AvailableDictionary;
  activePurchasedIds: ReadonlySet<string>;
  busy: boolean;
  error: string | null;
  onOpenChange: (open: boolean) => void;
  onDownloadAgain: (etymologies: boolean) => void;
};

function DetailsBody({
  installed,
  entry,
  activePurchasedIds,
  busy,
  error,
  onOpenChange,
  onDownloadAgain,
}: DetailsBodyProps) {
  const t = useTranslations("companion.dictionaries.detailsDialog");
  const common = useTranslations("companion.dictionaries");
  const locale = useLocale();

  const name = installed
    ? installedName(installed, locale, common("universal"))
    : entry
      ? availableName(entry, locale, common("universal"))
      : "";
  const source = installed?.source ?? entry?.source ?? "unspecified";
  const licence = entry?.licence || "";
  const paid = source === "readerDictPaid";
  const canDownloadAgain = Boolean(
    installed &&
      (entry?.offersEtymologies || installed.etymologies) &&
      (!paid || activePurchasedIds.has(installed.id)),
  );
  const wiktionaryData = installed
    ? formatDataVersion(installed.version, locale)
    : entry
      ? formatDate(entry.released, locale) ||
        formatDataVersion(entry.version, locale)
      : "";
  const size =
    installed && installed.sizeBytes > 0
      ? formatBytes(installed.sizeBytes)
      : common("unknown");

  return (
    <>
      <Dialog.Title className="text-lg font-semibold">{name}</Dialog.Title>
      <Dialog.Description className="sr-only">
        {t("description", { name })}
      </Dialog.Description>
      <dl className="grid grid-cols-[7rem_minmax(0,1fr)] gap-x-4 gap-y-2 text-sm">
        <dt className="text-kumo-subtle">{t("source")}</dt>
        <dd className="min-w-0 break-words">
          <Badge variant={source === "manual" ? "outline" : "secondary"}>
            {common(`sources.${source}`)}
          </Badge>
        </dd>
        <dt className="text-kumo-subtle">{t("licence")}</dt>
        <dd className="min-w-0 break-words whitespace-pre-line">
          {licence || common("unknown")}
        </dd>
        <dt className="text-kumo-subtle">{common("wiktionaryData")}</dt>
        <dd className="min-w-0 break-words">
          {wiktionaryData || common("unknown")}
          {installed?.availableVersion &&
          installed.availableVersion !== installed.version
            ? ` → ${formatDataVersion(installed.availableVersion, locale)}`
            : ""}
        </dd>
        <dt className="text-kumo-subtle">{t("headwords")}</dt>
        <dd className="min-w-0 break-words">
          {entry?.headwords
            ? formatCount(entry.headwords, locale)
            : common("unknown")}
        </dd>
        {installed ? (
          <>
            <dt className="text-kumo-subtle">{t("installedSize")}</dt>
            <dd className="min-w-0 break-words">{size}</dd>
          </>
        ) : null}
        {installed?.fileDate ? (
          <>
            <dt className="text-kumo-subtle">{t("fileUpdated")}</dt>
            <dd className="min-w-0 break-words">
              {formatDate(installed.fileDate, locale)}
              {installed.availableFileDate
                ? ` → ${formatDate(installed.availableFileDate, locale)}`
                : ""}
            </dd>
          </>
        ) : null}
        <dt className="text-kumo-subtle">{t("website")}</dt>
        <dd className="min-w-0 break-words">
          {entry?.website ? (
            <Link
              className="inline-flex items-center gap-1"
              href={dictionaryPageUrl(entry, locale)}
              rel="noreferrer"
              target="_blank"
              variant="inline"
            >
              {t("openDictionaryPage")}
              <ArrowSquareOutIcon aria-hidden size={14} />
            </Link>
          ) : (
            common("unknown")
          )}
        </dd>
      </dl>
      {canDownloadAgain && installed ? (
        <Button
          disabled={busy}
          type="button"
          variant="secondary"
          onClick={() => onDownloadAgain(!installed.etymologies)}
        >
          {installed.etymologies
            ? t("downloadAgainWithout")
            : t("downloadAgainWith")}
        </Button>
      ) : null}
      {error ? (
        <Text variant="error" size="sm">
          {error}
        </Text>
      ) : null}
      <div className="flex flex-wrap justify-end gap-2">
        <Button
          type="button"
          variant="secondary"
          onClick={() => onOpenChange(false)}
        >
          {common("close")}
        </Button>
      </div>
    </>
  );
}

export function DetailsDialog({
  open,
  installed,
  entry,
  activePurchasedIds,
  busy,
  error,
  onOpenChange,
  onDownloadAgain,
}: DetailsBodyProps & { open: boolean }) {
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <DictionaryDialog>
        <DetailsBody
          activePurchasedIds={activePurchasedIds}
          busy={busy}
          entry={entry}
          error={error}
          installed={installed}
          onDownloadAgain={onDownloadAgain}
          onOpenChange={onOpenChange}
        />
      </DictionaryDialog>
    </Dialog.Root>
  );
}

export function DeleteDialog({
  open,
  dictionary,
  activePurchasedIds,
  busy,
  error,
  onOpenChange,
  onDelete,
}: {
  open: boolean;
  dictionary?: InstalledDictionary;
  activePurchasedIds: ReadonlySet<string>;
  busy: boolean;
  error: string | null;
  onOpenChange: (open: boolean) => void;
  onDelete: (id: string) => void;
}) {
  const t = useTranslations("companion.dictionaries.deleteDialog");
  const common = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const name = dictionary
    ? installedName(dictionary, locale, common("universal"))
    : "";
  const manual = dictionary?.source === "manual";
  const unavailablePaid = Boolean(
    dictionary?.source === "readerDictPaid" &&
      !activePurchasedIds.has(dictionary.id),
  );

  return (
    <Dialog.Root open={open} role="alertdialog" onOpenChange={onOpenChange}>
      <DictionaryDialog>
        <Dialog.Title className="text-lg font-semibold">
          {t("title", { name })}
        </Dialog.Title>
        <Dialog.Description className="text-sm text-kumo-subtle">
          {manual
            ? t("manualDescription", { name })
            : unavailablePaid
              ? t("unavailableDescription")
              : t("description", { name })}
        </Dialog.Description>
        {manual ? (
          <div className="flex items-start gap-2 rounded-lg bg-kumo-warning-tint p-3 text-sm text-kumo-warning">
            <WarningCircleIcon aria-hidden className="shrink-0" size={18} />
            <span>{t("manualWarning")}</span>
          </div>
        ) : null}
        {error ? (
          <Text variant="error" size="sm">
            {error}
          </Text>
        ) : null}
        <div className="flex flex-wrap justify-end gap-2">
          <Button
            type="button"
            variant="secondary"
            onClick={() => onOpenChange(false)}
          >
            {common("cancel")}
          </Button>
          <Button
            disabled={busy || !dictionary}
            type="button"
            variant="destructive"
            onClick={() => dictionary && onDelete(dictionary.id)}
          >
            {common("delete")}
          </Button>
        </div>
      </DictionaryDialog>
    </Dialog.Root>
  );
}
