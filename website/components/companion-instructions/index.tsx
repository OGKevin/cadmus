"use client";

import { Panel } from "@/components/panel";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";

export function CompanionInstructions() {
  const t = useTranslations("companion");

  return (
    <Panel className="flex w-full max-w-3xl flex-col gap-3 p-6">
      <Text variant="secondary">{t("instructions")}</Text>
    </Panel>
  );
}
