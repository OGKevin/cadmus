"use client";

import { Button, LinkButton } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { useLocale, useTranslations } from "next-intl";
import { Panel } from "@/components/panel";
import type { CompanionStatus } from "@/lib/companion";
import { apiHref, guideHref, rustApiHref } from "@/lib/doc-hrefs";

export function CompanionHome({
  status,
  onSettings,
  onLogs,
  onOta,
  onDictionaries,
}: {
  status: CompanionStatus;
  onSettings: () => void;
  onLogs: () => void;
  onOta: () => void;
  onDictionaries: () => void;
}) {
  const t = useTranslations("companion");
  const ota = useTranslations("companion.ota");
  const dictionaries = useTranslations("companion.dictionaries");
  const docs = useTranslations("docs");
  const locale = useLocale();

  return (
    <div className="mx-auto flex min-h-0 w-full max-w-3xl flex-1 flex-col gap-8 overflow-y-auto p-0.5 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
      <div className="grid gap-4 sm:grid-cols-3">
        <Info label={t("deviceName")} value={status.hostname} />
        <Info label={t("deviceLanguage")} value={status.locale} />
        <Info label={t("version")} value={status.version} />
      </div>
      <div className="flex flex-wrap gap-3">
        <LinkButton href={guideHref(locale)} variant="secondary">
          {docs("userGuide.label")}
        </LinkButton>
        <LinkButton href={apiHref(locale)} variant="secondary">
          {docs("apiExplorer.label")}
        </LinkButton>
        <LinkButton href={rustApiHref(locale)} variant="secondary">
          {docs("rustApi.label")}
        </LinkButton>
        <Button type="button" variant="secondary" onClick={onSettings}>
          {t("settings")}
        </Button>
        <Button type="button" variant="secondary" onClick={onLogs}>
          {t("logs")}
        </Button>
        <Button type="button" variant="secondary" onClick={onOta}>
          {ota("title")}
        </Button>
        <Button type="button" variant="secondary" onClick={onDictionaries}>
          {dictionaries("title")}
        </Button>
      </div>
    </div>
  );
}

export function Info({ label, value }: { label: string; value: string }) {
  return (
    <Panel className="min-w-0 bg-transparent">
      <Text variant="secondary" size="sm">
        {label}
      </Text>
      <div className="break-all">
        <Text>{value}</Text>
      </div>
    </Panel>
  );
}
