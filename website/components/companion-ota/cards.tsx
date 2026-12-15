"use client";

import { Badge } from "@cloudflare/kumo/components/badge";
import { Button, LinkButton } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { ArrowSquareOutIcon } from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import type {
  OtaMainBranch,
  OtaPullRequest,
  OtaStableRelease,
} from "@/lib/companion";
import {
  mainInstallBuild,
  relativeTime,
  REPO_URL,
  shortSha,
} from "@/lib/companion-ota";
import { Card } from "./card";
import { BuildProgress, StatusBadge, StatusDot } from "./status";

export function StableCard({
  release,
  onInstall,
}: {
  release: OtaStableRelease;
  onInstall: () => void;
}) {
  const t = useTranslations("companion.ota");
  const note = {
    newer: t("releaseNewer"),
    equal: t("releaseEqual"),
    older: t("releaseOlder"),
    incomparable: t("releaseIncomparable"),
    unspecified: t("releaseIncomparable"),
  }[release.comparison];
  return (
    <Card>
      <div className="flex flex-wrap items-center gap-2">
        <Text>{release.tag}</Text>
        {release.comparison === "newer" ? (
          <Badge variant="success">{t("updateAvailable")}</Badge>
        ) : (
          <Badge variant="secondary">{t("upToDate")}</Badge>
        )}
        <Badge variant="outline">{t("noSignInNeeded")}</Badge>
      </div>
      <Text variant="secondary" size="sm">
        {note}
      </Text>
      <div className="flex flex-wrap gap-2">
        <Button
          disabled={release.comparison !== "newer"}
          type="button"
          variant="primary"
          onClick={onInstall}
        >
          {t("install")}
        </Button>
        <LinkButton
          external
          href={`${REPO_URL}/releases/tag/${release.tag}`}
          icon={ArrowSquareOutIcon}
          variant="ghost"
        >
          {t("releaseNotes")}
        </LinkButton>
      </div>
    </Card>
  );
}

export function MainCard({
  branch,
  onInstall,
}: {
  branch: OtaMainBranch;
  onInstall: () => void;
}) {
  const t = useTranslations("companion.ota");
  const locale = useLocale();
  const build = mainInstallBuild(branch);
  return (
    <Card>
      <div className="flex flex-wrap items-center gap-2">
        <Text>{branch.commit}</Text>
        <StatusBadge status={branch.status} />
      </div>
      <Text variant="secondary" size="sm">
        <code className="break-all">{branch.headSha}</code>
      </Text>
      <BuildProgress status={branch.status} />
      {branch.status.state !== "ready" && branch.latestReady ? (
        <Text variant="secondary" size="sm">
          {t("latestReady", {
            sha: shortSha(branch.latestReady.headSha),
            time: relativeTime(branch.latestReady.finished, locale),
          })}
        </Text>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button
          disabled={!build}
          type="button"
          variant="primary"
          onClick={onInstall}
        >
          {build
            ? t("installBuild", { sha: shortSha(build.headSha) })
            : t("install")}
        </Button>
        <LinkButton
          external
          href={`${REPO_URL}/commit/${branch.headSha}`}
          icon={ArrowSquareOutIcon}
          variant="ghost"
        >
          {t("commit")}
        </LinkButton>
      </div>
    </Card>
  );
}

export function PrCard({
  pr,
  onInstall,
}: {
  pr: OtaPullRequest;
  onInstall: () => void;
}) {
  const t = useTranslations("companion.ota");
  const locale = useLocale();
  const [expanded, setExpanded] = useState(false);
  return (
    <Card>
      <div className="flex min-w-0 flex-col gap-1">
        <a
          className="font-medium hover:underline"
          href={`${REPO_URL}/pull/${pr.number}`}
          rel="noreferrer"
          target="_blank"
        >
          #{pr.number} {pr.title}
        </a>
        <Text variant="secondary" size="sm">
          {t("updated", {
            author: pr.author,
            time: relativeTime(pr.updated, locale),
            sha: shortSha(pr.headSha),
          })}
        </Text>
      </div>
      <PrBadges pr={pr} />
      <div>
        <p
          className={`whitespace-pre-line text-sm text-kumo-subtle ${expanded ? "" : "line-clamp-3"}`}
        >
          {pr.description}
        </p>
        <button
          className="text-sm text-kumo-link"
          type="button"
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? t("less") : t("more")}
        </button>
      </div>
      <BuildProgress status={pr.status} />
      <div className="flex flex-wrap gap-2">
        <Button
          disabled={pr.status.state !== "ready"}
          type="button"
          variant="primary"
          onClick={onInstall}
        >
          {t("install")}
        </Button>
        <LinkButton
          external
          href={`${REPO_URL}/pull/${pr.number}`}
          icon={ArrowSquareOutIcon}
          variant="ghost"
        >
          {t("openOnGitHub")}
        </LinkButton>
      </div>
    </Card>
  );
}

export function PrRow({
  pr,
  onOpen,
}: {
  pr: OtaPullRequest;
  onOpen: () => void;
}) {
  const t = useTranslations("companion.ota");
  const locale = useLocale();
  return (
    <div className="flex items-start gap-1">
      <button
        className="flex min-w-0 flex-1 flex-col gap-1 p-3 text-left hover:bg-kumo-tint"
        type="button"
        onClick={onOpen}
      >
        <span className="flex min-w-0 items-center gap-2">
          <StatusDot status={pr.status} />
          <span className="truncate font-medium">
            #{pr.number} {pr.title}
          </span>
        </span>
        <span className="flex flex-wrap items-center gap-1.5 pl-4">
          <PrBadges pr={pr} />
          <Text variant="secondary" size="sm">
            {t("byAuthor", {
              author: pr.author,
              time: relativeTime(pr.updated, locale),
            })}
          </Text>
          <code className="text-xs text-kumo-subtle">
            {shortSha(pr.headSha)}
          </code>
        </span>
      </button>
      <a
        aria-label={t("openOnGitHub")}
        className="p-3 text-kumo-subtle hover:text-kumo-default"
        href={`${REPO_URL}/pull/${pr.number}`}
        rel="noreferrer"
        target="_blank"
      >
        <ArrowSquareOutIcon size={16} />
      </a>
    </div>
  );
}

export function PrBadges({ pr }: { pr: OtaPullRequest }) {
  const t = useTranslations("companion.ota");
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      <StatusBadge status={pr.status} />
      {pr.draft ? <Badge variant="outline">{t("draft")}</Badge> : null}
      {pr.fork ? <Badge variant="warning">{t("fork")}</Badge> : null}
      {pr.state === "closed" || pr.state === "merged" ? (
        <Badge variant="secondary">{t("closed")}</Badge>
      ) : null}
    </div>
  );
}
