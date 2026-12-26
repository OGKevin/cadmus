"use client";

import { Badge } from "@cloudflare/kumo/components/badge";
import { Button } from "@cloudflare/kumo/components/button";
import { Meter } from "@cloudflare/kumo/components/meter";
import { Text } from "@cloudflare/kumo/components/text";
import { useLocale, useTranslations } from "next-intl";
import type {
  AvailableDictionary,
  DictionaryInstall,
  InstallFailure,
  InstalledDictionary,
} from "@/lib/companion";
import {
  availableName,
  formatBytes,
  installedName,
} from "@/lib/companion-dictionaries";

const FAILURE_KEYS: Record<InstallFailure, string> = {
  download: "download",
  damaged: "damaged",
  insufficientSpace: "insufficientSpace",
  storage: "storage",
  notIncluded: "notIncluded",
  licenseRejected: "licenseRejected",
  unspecified: "unspecified",
};

export function isActiveInstall(install: DictionaryInstall): boolean {
  return (
    install.phase === "queued" ||
    install.phase === "downloading" ||
    install.phase === "unpacking"
  );
}

export function InProgress({
  installs,
  installed,
  available,
  busyId,
  onCancel,
  onRetry,
  onDismiss,
}: {
  installs: DictionaryInstall[];
  installed: InstalledDictionary[];
  available: AvailableDictionary[];
  busyId: string | null;
  onCancel: (id: string) => void;
  onRetry: (install: DictionaryInstall) => void;
  onDismiss: (id: string) => void;
}) {
  const t = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const universal = t("universal");

  function nameFor(install: DictionaryInstall): string {
    const onDevice = installed.find((item) => item.id === install.id);
    if (onDevice) return installedName(onDevice, locale, universal);
    const offered = available.find((entry) => entry.id === install.id);
    return offered ? availableName(offered, locale, universal) : install.id;
  }

  return (
    <section className="flex flex-col gap-3 rounded-xl border border-kumo-line bg-kumo-base p-4">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <Text as="h2" variant="heading">
          {t("progress.title")}
        </Text>
        <Text variant="secondary" size="sm">
          {t("progress.count", { count: installs.length })}
        </Text>
      </div>
      <ul className="flex flex-col divide-y divide-kumo-line">
        {installs.map((install) => {
          const busy = busyId === install.id;
          return (
            <li
              className="flex flex-col gap-2 py-3 first:pt-0 last:pb-0"
              key={`${install.id}-${install.phase}`}
            >
              <div className="flex flex-wrap items-start justify-between gap-2">
                <div className="flex min-w-0 flex-col gap-1">
                  <Text bold>{nameFor(install)}</Text>
                  {install.etymologies ? (
                    <Badge variant="secondary">{t("withEtymologies")}</Badge>
                  ) : null}
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  {install.phase === "failed" ? (
                    <>
                      <Button
                        disabled={busy}
                        size="sm"
                        type="button"
                        variant="secondary"
                        onClick={() => onRetry(install)}
                      >
                        {t("retry")}
                      </Button>
                      <Button
                        disabled={busy}
                        size="sm"
                        type="button"
                        variant="ghost"
                        onClick={() => onDismiss(install.id)}
                      >
                        {t("dismiss")}
                      </Button>
                    </>
                  ) : (
                    <Button
                      disabled={busy}
                      size="sm"
                      type="button"
                      variant="ghost"
                      onClick={() => onCancel(install.id)}
                    >
                      {t("cancel")}
                    </Button>
                  )}
                </div>
              </div>
              {install.phase === "downloading" ? (
                <Meter
                  customValue={
                    install.totalBytes > 0
                      ? t("progress.bytesOf", {
                          downloaded: formatBytes(install.downloadedBytes),
                          total: formatBytes(install.totalBytes),
                        })
                      : t("progress.downloaded", {
                          size: formatBytes(install.downloadedBytes),
                        })
                  }
                  label={t("phases.downloading")}
                  max={install.totalBytes > 0 ? install.totalBytes : 1}
                  showValue={false}
                  value={install.totalBytes > 0 ? install.downloadedBytes : 0}
                />
              ) : install.phase === "failed" ? (
                <Text variant="error" size="sm">
                  {t("progress.failed")}:{" "}
                  {t(`failures.${FAILURE_KEYS[install.failure]}`)}
                </Text>
              ) : (
                <Text variant="secondary" size="sm">
                  {t(`phases.${install.phase}`)}
                </Text>
              )}
            </li>
          );
        })}
      </ul>
      <Text variant="secondary" size="sm">
        {t("progress.stopsWithCompanion")}
      </Text>
    </section>
  );
}
