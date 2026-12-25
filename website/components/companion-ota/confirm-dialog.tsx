"use client";

import { Button, LinkButton } from "@cloudflare/kumo/components/button";
import { Dialog } from "@cloudflare/kumo/components/dialog";
import { Text } from "@cloudflare/kumo/components/text";
import { ArrowSquareOutIcon, WarningIcon } from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import {
  REPO_URL,
  shortSha,
  targetInstallable,
  type Target,
} from "@/lib/companion-ota";
import { PrBadges } from "./cards";
import type { Layout } from "./layout-toggle";
import { BuildProgress } from "./status";

export function ConfirmDialog({
  target,
  layout,
  label,
  error,
  installing,
  onCancel,
  onConfirm,
}: {
  target: Target;
  layout: Layout;
  label: string;
  error: string | null;
  installing: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const t = useTranslations("companion.ota");
  const tCommon = useTranslations("companion");
  const pr = target.kind === "pr" ? target.pr : undefined;
  const installable = targetInstallable(target);
  return (
    <Dialog.Root
      open
      onOpenChange={(next) => {
        if (!next && !installing) onCancel();
      }}
    >
      <Dialog
        className="top-1/2 flex max-h-[calc(100dvh-2rem)] -translate-y-1/2 flex-col gap-4 overflow-hidden p-6 sm:top-1/2"
        size="lg"
      >
        <Dialog.Title className="text-lg font-semibold">
          {installable
            ? t("confirmTitle", { target: label })
            : t("confirmTitlePr", { number: pr?.number ?? 0 })}
        </Dialog.Title>
        <Dialog.Description className="sr-only">{label}</Dialog.Description>
        {pr ? (
          <div className="flex min-h-0 flex-col gap-2 overflow-hidden">
            <Text DANGEROUS_className="line-clamp-2 break-words">
              {pr.title}
            </Text>
            <Text variant="secondary" size="sm">
              @{pr.author} · <code>{shortSha(pr.headSha)}</code>
            </Text>
            <PrBadges pr={pr} />
            {layout === "compact" ? (
              <>
                <p className="line-clamp-4 break-words whitespace-pre-line text-sm text-kumo-subtle">
                  {pr.description}
                </p>
                <BuildProgress status={pr.status} />
              </>
            ) : null}
            {pr.fork && installable ? (
              <div className="flex gap-2 rounded-lg bg-kumo-warning-tint p-3 text-sm text-kumo-warning">
                <WarningIcon className="shrink-0" size={18} />
                <span>{t("forkWarning", { author: pr.author })}</span>
              </div>
            ) : null}
          </div>
        ) : null}
        {installable ? (
          <Text variant="secondary" size="sm">
            {t("handOffNote")}
          </Text>
        ) : null}
        {error ? (
          <Text variant="error" size="sm">
            {error}
          </Text>
        ) : null}
        <div className="flex shrink-0 flex-wrap justify-end gap-2">
          {pr ? (
            <LinkButton
              external
              href={`${REPO_URL}/pull/${pr.number}`}
              icon={ArrowSquareOutIcon}
              variant="ghost"
            >
              {t("github")}
            </LinkButton>
          ) : null}
          <Button
            disabled={installing}
            type="button"
            variant="secondary"
            onClick={onCancel}
          >
            {installable ? tCommon("cancel") : t("close")}
          </Button>
          {installable ? (
            <Button
              disabled={installing}
              type="button"
              variant="primary"
              onClick={onConfirm}
            >
              {t("installAndHandOff")}
            </Button>
          ) : null}
        </div>
        {installing ? (
          <Text variant="secondary" size="sm">
            {t("installing")}
          </Text>
        ) : null}
      </Dialog>
    </Dialog.Root>
  );
}
