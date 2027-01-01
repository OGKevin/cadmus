"use client";

import { Badge } from "@cloudflare/kumo/components/badge";
import { Button } from "@cloudflare/kumo/components/button";
import { Empty } from "@cloudflare/kumo/components/empty";
import { Table } from "@cloudflare/kumo/components/table";
import { Text } from "@cloudflare/kumo/components/text";
import {
  CheckCircleIcon,
  CloudArrowDownIcon,
  KeyIcon,
  ShoppingCartIcon,
} from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import type { PurchasedDictionary } from "@/lib/companion-reader-dict";
import { dictionaryName } from "@/lib/companion-dictionaries";
import type { Layout } from "./entries";

export function PurchasedSection({
  purchases,
  installedIds,
  layout,
  busyId,
  onInstall,
  onRestore,
  onRemove,
  onBrowsePaid,
}: {
  /** Null when the purchases could not be loaded; only Restore is shown then. */
  purchases: PurchasedDictionary[] | null;
  installedIds: Set<string>;
  layout: Layout;
  busyId: string | null;
  onInstall: (id: string) => void;
  onRestore: () => void;
  onRemove: (dictionary: PurchasedDictionary) => void;
  onBrowsePaid: () => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const universal = t("universal");

  function kindLabel(dictionary: PurchasedDictionary) {
    return t(`dictionaryKinds.${dictionary.kind}`);
  }

  function status(dictionary: PurchasedDictionary, singleLine = false) {
    if (dictionary.status === "needsRestore") {
      return (
        <div
          className={
            singleLine
              ? "flex flex-nowrap items-center justify-end gap-2 whitespace-nowrap"
              : "flex flex-wrap items-center justify-end gap-2"
          }
        >
          <Badge variant="warning">{t("needsRestoring")}</Badge>
          <Button
            icon={KeyIcon}
            type="button"
            variant="secondary"
            onClick={onRestore}
          >
            {t("restore")}
          </Button>
          <Button
            type="button"
            variant="secondary-destructive"
            onClick={() => onRemove(dictionary)}
          >
            {t("remove")}
          </Button>
        </div>
      );
    }
    if (dictionary.status === "revoked") {
      return <Badge variant="outline">{t("refunded")}</Badge>;
    }
    if (dictionary.status === "unspecified") {
      return <Badge variant="outline">{t("statusUnknown")}</Badge>;
    }
    if (installedIds.has(dictionary.id)) {
      return (
        <Badge icon={CheckCircleIcon} variant="success">
          {t("installedMarker")}
        </Badge>
      );
    }
    return (
      <Button
        disabled={busyId === dictionary.id}
        icon={CloudArrowDownIcon}
        type="button"
        variant="secondary"
        onClick={() => onInstall(dictionary.id)}
      >
        {t("install")}
      </Button>
    );
  }

  function reason(dictionary: PurchasedDictionary) {
    if (dictionary.status === "active") {
      return null;
    }
    const installed = installedIds.has(dictionary.id);
    if (dictionary.status === "needsRestore") {
      if (dictionary.kind === "monolingual") {
        return (
          <Text variant="secondary" size="sm">
            {t(
              installed
                ? "freeNeedsRestoreInstalled"
                : "freeNeedsRestoreNotInstalled",
            )}
          </Text>
        );
      }
      return (
        <div className="flex flex-col gap-1">
          {installed ? (
            <Text variant="secondary" size="sm">
              {t("needsRestoreInstalled")}
            </Text>
          ) : null}
          <Text variant="secondary" size="sm">
            {t("needsRestoreDescription")}
          </Text>
        </div>
      );
    }
    const text =
      dictionary.status === "revoked"
        ? t(installed ? "refundedInstalled" : "refundedNotInstalled")
        : t("statusUnknownDescription");
    return (
      <Text variant="secondary" size="sm">
        {text}
      </Text>
    );
  }

  function restoreButton() {
    return (
      <Button
        icon={KeyIcon}
        type="button"
        variant="secondary"
        onClick={onRestore}
      >
        {t("restorePurchase")}
      </Button>
    );
  }

  function details(dictionary: PurchasedDictionary) {
    return [
      kindLabel(dictionary),
      dictionary.order ? t("purchaseOrder", { order: dictionary.order }) : "",
    ]
      .filter((part) => part !== "")
      .join(" · ");
  }

  return (
    <section className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Text as="h2" size="lg" variant="heading">
          {t("purchasedTitle")}
        </Text>
        {restoreButton()}
      </div>
      {purchases === null ? null : purchases.length === 0 ? (
        <Empty
          contents={
            <div className="flex flex-wrap justify-center gap-2">
              <Button type="button" variant="primary" onClick={onBrowsePaid}>
                {t("browsePaid")}
              </Button>
              {restoreButton()}
            </div>
          }
          description={t("nothingPurchasedDescription")}
          icon={<ShoppingCartIcon size={40} />}
          size="sm"
          title={t("nothingPurchasedTitle")}
        />
      ) : layout === "cards" ? (
        <ul className="flex flex-col gap-3">
          {purchases.map((dictionary) => (
            <li
              className="flex flex-col gap-3 rounded-lg border border-kumo-line bg-kumo-base p-4"
              key={dictionary.id}
            >
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="flex min-w-0 flex-col gap-1">
                  <span className="break-words font-medium text-kumo-default">
                    {dictionaryName(dictionary, locale, universal)}
                  </span>
                  <Text variant="secondary" size="sm">
                    {details(dictionary)}
                  </Text>
                  {reason(dictionary)}
                </div>
                <div className="flex shrink-0 flex-wrap justify-end gap-2">
                  {status(dictionary)}
                </div>
              </div>
            </li>
          ))}
        </ul>
      ) : (
        <div className="overflow-x-auto rounded-xl border border-kumo-line bg-kumo-base">
          <Table className="min-w-[640px]">
            <Table.Header variant="compact">
              <Table.Row>
                <Table.Head>{t("dictionaryColumn")}</Table.Head>
                <Table.Head>{t("typeColumn")}</Table.Head>
                <Table.Head>{t("orderColumn")}</Table.Head>
                <Table.Head className="text-right">
                  {t("actionsColumn")}
                </Table.Head>
              </Table.Row>
            </Table.Header>
            <Table.Body>
              {purchases.map((dictionary) => (
                <Table.Row key={dictionary.id}>
                  <Table.Cell>
                    <div className="flex min-w-0 flex-col gap-1">
                      <span className="max-w-[24rem] break-words font-medium text-kumo-default">
                        {dictionaryName(dictionary, locale, universal)}
                      </span>
                      {reason(dictionary)}
                    </div>
                  </Table.Cell>
                  <Table.Cell className="whitespace-nowrap">
                    {kindLabel(dictionary)}
                  </Table.Cell>
                  <Table.Cell className="whitespace-nowrap">
                    {dictionary.order}
                  </Table.Cell>
                  <Table.Cell className="whitespace-nowrap">
                    <div className="flex justify-end">
                      {status(dictionary, true)}
                    </div>
                  </Table.Cell>
                </Table.Row>
              ))}
            </Table.Body>
          </Table>
        </div>
      )}
    </section>
  );
}
