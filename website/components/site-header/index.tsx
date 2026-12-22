"use client";

import { cn } from "@cloudflare/kumo";
import { useLocale } from "next-intl";
import type { ReactNode } from "react";
import { AreaSwitcher, type SiteArea } from "@/components/area-switcher/index";
import { ThemeControl } from "@/components/guide/layout/theme-control";
import { GuideSearch } from "@/components/guide/search/index";
import { LanguageSwitcher } from "@/components/language-switcher/index";

const LANGUAGE_WRAPPER_CLASS = [
  "max-md:[&>div>button]:h-9",
  "max-md:[&>div>button]:w-9",
  "max-md:[&>div>button]:justify-center",
  "max-md:[&>div>button]:gap-0",
  "max-md:[&>div>button]:p-0",
  "max-md:[&>div>button>span]:hidden",
].join(" ");

export type SiteTopbarProps = {
  current: SiteArea;
  onSelect?: Partial<
    Record<
      "companion" | "settings" | "logs" | "ota" | "dictionaries",
      () => void
    >
  >;
  deviceConnected?: boolean;
  sidebarTrigger?: ReactNode;
  className?: string;
};

export function SiteTopbar({
  current,
  onSelect,
  deviceConnected,
  sidebarTrigger,
  className,
}: SiteTopbarProps) {
  const locale = useLocale();

  return (
    <header
      className={cn(
        "sticky top-0 z-30 flex h-14 items-center gap-2 border-b border-kumo-line bg-kumo-base px-3",
        className,
      )}
    >
      {sidebarTrigger}
      <AreaSwitcher
        current={current}
        onSelect={onSelect}
        deviceConnected={deviceConnected}
      />
      <div className="ml-auto flex items-center gap-2">
        <GuideSearch locale={locale} />
        <ThemeControl />
        <div className={LANGUAGE_WRAPPER_CLASS}>
          <LanguageSwitcher />
        </div>
      </div>
    </header>
  );
}

export function SiteHeader() {
  return <SiteTopbar current="home" />;
}
