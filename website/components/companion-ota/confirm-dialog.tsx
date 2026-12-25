"use client";

import { LinkButton } from "@cloudflare/kumo/components/button";
import { LayerDialog } from "@cloudflare/kumo/components/layer-dialog";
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
    <LayerDialog.Root
      open
      dismissDisabled={installing}
      onOpenChange={(next) => {
        if (!next) onCancel();
      }}
    >
      <LayerDialog.Content size="lg" closeLabel={t("close")}>
        <LayerDialog.Title>
          {installable
            ? t("confirmTitle", { target: label })
            : t("confirmTitlePr", { number: pr?.number ?? 0 })}
        </LayerDialog.Title>
        <LayerDialog.Body>
          <div className="flex flex-col gap-4">
            {pr ? (
              <div className="flex flex-col gap-2">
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
            {pr ? (
              <div className="self-start">
                <LinkButton
                  external
                  href={`${REPO_URL}/pull/${pr.number}`}
                  icon={ArrowSquareOutIcon}
                  variant="ghost"
                >
                  {t("github")}
                </LinkButton>
              </div>
            ) : null}
            {installing ? (
              <Text variant="secondary" size="sm">
                {t("installing")}
              </Text>
            ) : null}
          </div>
        </LayerDialog.Body>
        {installable ? (
          <LayerDialog.Actions dismissLabel={tCommon("cancel")}>
            <LayerDialog.Action disabled={installing} onClick={onConfirm}>
              {t("installAndHandOff")}
            </LayerDialog.Action>
          </LayerDialog.Actions>
        ) : null}
      </LayerDialog.Content>
    </LayerDialog.Root>
  );
}
