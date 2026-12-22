"use client";

import { useTranslations } from "next-intl";
import { AreaSwitcher } from "@/components/area-switcher/index";
import { LanguageSwitcher } from "@/components/language-switcher/index";

export type CompanionTopBarView = "home" | "settings" | "logs" | "ota";

export function CompanionTopBar({
  view,
  version,
  onHome,
  onSettings,
  onLogs,
  onOta,
  deviceConnected = false,
}: {
  view: CompanionTopBarView;
  version: string;
  onHome: () => void;
  onSettings: () => void;
  onLogs: () => void;
  onOta: () => void;
  deviceConnected?: boolean;
}) {
  const t = useTranslations("companion");

  return (
    <header className="sticky top-0 z-20 grid h-14 shrink-0 grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-2 border-b border-kumo-line bg-kumo-base px-4">
      <div className="flex min-w-0 items-center">
        <AreaSwitcher
          current={view === "home" ? "companion" : view}
          onSelect={{ settings: onSettings, logs: onLogs, ota: onOta }}
          deviceConnected={deviceConnected}
        />
      </div>
      <button
        type="button"
        className="whitespace-nowrap text-sm font-medium"
        onClick={onHome}
      >
        {version ? `Cadmus ${version}` : t("home")}
      </button>
      <div className="flex min-w-0 items-center justify-end">
        <LanguageSwitcher />
      </div>
    </header>
  );
}
