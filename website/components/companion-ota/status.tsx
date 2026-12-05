"use client";

import { Badge } from "@cloudflare/kumo/components/badge";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import { useLocale, useTranslations } from "next-intl";
import type { OtaBuildStatus } from "@/lib/companion";
import { buildFinished, relativeTime } from "@/lib/companion-ota";

export function StatusBadge({ status }: { status: OtaBuildStatus }) {
  const t = useTranslations("companion.ota");
  switch (status.state) {
    case "ready":
      return <Badge variant="success">{t("ready")}</Badge>;
    case "building":
      return <Badge variant="info">{t("building")}</Badge>;
    case "failed":
      return <Badge variant="error">{t("buildFailed")}</Badge>;
    case "unspecified":
      return (
        <span className="flex items-center gap-1.5 text-sm text-kumo-subtle">
          <Loader aria-label={t("statusLoading")} size="sm" />
          {t("statusLoading")}
        </span>
      );
    case "none":
      return (
        <Badge variant="secondary">
          {status.reason === "expired"
            ? t("buildExpired")
            : status.reason === "waiting"
              ? t("waitingToBuild")
              : t("noBuild")}
        </Badge>
      );
  }
}

export function StatusDot({ status }: { status: OtaBuildStatus }) {
  const color = {
    ready: "bg-kumo-success",
    building: "bg-kumo-info animate-pulse",
    failed: "bg-kumo-danger",
    none: "bg-kumo-badge-neutral",
    unspecified: "bg-kumo-badge-neutral animate-pulse",
  }[status.state];
  return (
    <span aria-hidden className={`size-2 shrink-0 rounded-full ${color}`} />
  );
}

export function BuildProgress({ status }: { status: OtaBuildStatus }) {
  const t = useTranslations("companion.ota");
  const locale = useLocale();
  if (status.state === "building") {
    const percent =
      status.stepsTotal > 0
        ? Math.round((status.stepsDone / status.stepsTotal) * 100)
        : 0;
    return (
      <div className="flex flex-col gap-1">
        <div
          aria-valuemax={status.stepsTotal}
          aria-valuemin={0}
          aria-valuenow={status.stepsDone}
          className="h-2 overflow-hidden rounded-full bg-kumo-fill"
          role="progressbar"
        >
          <div
            className="h-full bg-kumo-info"
            style={{ width: `${percent}%` }}
          />
        </div>
        <Text variant="secondary" size="sm">
          {t("step", {
            done: status.stepsDone,
            total: status.stepsTotal,
            time: relativeTime(status.started, locale),
          })}
        </Text>
      </div>
    );
  }
  if (status.state === "unspecified") return null;
  const text =
    status.state === "ready"
      ? t("built", { time: relativeTime(buildFinished(status), locale) })
      : status.state === "failed"
        ? t("buildFailedAt", {
            time: relativeTime(buildFinished(status), locale),
          })
        : status.reason === "expired"
          ? t("expiredNote")
          : status.reason === "waiting"
            ? t("pendingNote")
            : t("skippedNote");
  return (
    <Text variant="secondary" size="sm">
      {text}
    </Text>
  );
}
