"use client";

import { useTranslations } from "next-intl";
import { DocsMenu } from "@/components/docs-menu/index";
import { LanguageSwitcher } from "@/components/language-switcher/index";

export function CompanionTopBar({
  settingsCurrent,
  logsCurrent,
  otaCurrent,
  version,
  onHome,
  onSettings,
  onLogs,
  onOta,
}: {
  settingsCurrent: boolean;
  logsCurrent: boolean;
  otaCurrent: boolean;
  version: string;
  onHome: () => void;
  onSettings: () => void;
  onLogs: () => void;
  onOta: () => void;
}) {
  const t = useTranslations("companion");

  return (
    <header className="sticky top-0 z-20 flex h-14 shrink-0 items-center border-b border-kumo-line bg-kumo-base px-4">
      <button
        type="button"
        className="absolute left-1/2 -translate-x-1/2 text-sm font-medium"
        onClick={onHome}
      >
        {version ? `Cadmus ${version}` : t("home")}
      </button>
      <DocsMenu
        settingsCurrent={settingsCurrent}
        onSettings={onSettings}
        logsCurrent={logsCurrent}
        onLogs={onLogs}
        otaCurrent={otaCurrent}
        onOta={onOta}
      />
      <div className="ml-auto">
        <LanguageSwitcher />
      </div>
    </header>
  );
}
