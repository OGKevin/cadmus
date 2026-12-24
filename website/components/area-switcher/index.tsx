"use client";

import { DropdownMenu } from "@cloudflare/kumo/components/dropdown";
import {
  ArrowsClockwiseIcon,
  BookOpenIcon,
  BracketsCurlyIcon,
  CaretUpDownIcon,
  CheckIcon,
  CodeIcon,
  GearIcon,
  ListBulletsIcon,
} from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import { useRef, useState } from "react";
import {
  apiHref,
  companionLogsHref,
  companionOtaHref,
  companionSettingsHref,
  guideHref,
  rustApiHref,
} from "@/lib/doc-hrefs";
import {
  checkDeviceForMenu,
  createOneShotDeviceCheck,
  type DeviceMenuCheck,
} from "@/lib/device-menu";

export type SiteArea =
  | "docs"
  | "api"
  | "companion"
  | "settings"
  | "logs"
  | "ota";

export type AreaSwitcherProps = {
  current: SiteArea;
  /** Opens a Companion page in place instead of following its link. */
  onSelect?: Partial<Record<"settings" | "logs" | "ota", () => void>>;
  deviceConnected?: boolean;
  /** Replaces the live device check, for stories and tests. */
  deviceCheck?: DeviceMenuCheck;
};

type ItemClick = {
  preventDefault: () => void;
  metaKey?: boolean;
  ctrlKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
  button?: number;
};

function activateInPlace(event: ItemClick, onSelect?: () => void) {
  if (!onSelect) return;
  if (
    event.metaKey ||
    event.ctrlKey ||
    event.shiftKey ||
    event.altKey ||
    (event.button !== undefined && event.button !== 0)
  ) {
    return;
  }
  event.preventDefault();
  onSelect();
}

export function AreaSwitcher({
  current,
  onSelect,
  deviceConnected = false,
  deviceCheck,
}: AreaSwitcherProps) {
  const t = useTranslations("docs.switcher");
  const docs = useTranslations("docs");
  const api = useTranslations("apiExplorer");
  const companion = useTranslations("companion");
  const ota = useTranslations("companion.ota");
  const locale = useLocale();
  const [open, setOpen] = useState(false);
  const [deviceServed, setDeviceServed] = useState(false);
  const localCheckRef = useRef<(() => Promise<boolean>) | null>(null);
  const showCompanion = deviceServed || deviceConnected;

  const labels: Record<SiteArea, string> = {
    docs: t("docs"),
    api: api("title"),
    companion: t("companion"),
    settings: companion("settings"),
    logs: companion("logs"),
    ota: ota("title"),
  };
  const currentLabel = labels[current];

  function startDeviceCheck() {
    const check = deviceCheck
      ? (localCheckRef.current ??= createOneShotDeviceCheck(deviceCheck))
      : checkDeviceForMenu;
    void check().then((served) => {
      if (served) setDeviceServed(true);
    });
  }

  function handleOpenChange(next: boolean) {
    setOpen(next);
    if (next && !showCompanion) startDeviceCheck();
  }

  return (
    <DropdownMenu open={open} onOpenChange={handleOpenChange}>
      <DropdownMenu.Trigger
        render={<button type="button" />}
        aria-label={t("label", { area: currentLabel })}
        className="group flex h-8.5 max-w-full min-w-0 cursor-pointer items-center gap-1.5 rounded-lg px-2.5 text-sm font-semibold text-kumo-default hover:bg-kumo-tint data-popup-open:bg-kumo-tint focus:outline-hidden focus-visible:ring-2 focus-visible:ring-kumo-brand focus-visible:ring-inset"
      >
        <span className="min-w-0 truncate">{currentLabel}</span>
        <CaretUpDownIcon
          size={14}
          className="shrink-0 text-kumo-subtle"
          aria-hidden
        />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Positioner align="start" className="z-50">
          <DropdownMenu.Popup className="min-w-52">
            <DropdownMenu.LinkItem
              href={guideHref(locale)}
              icon={BookOpenIcon}
              closeOnClick
              aria-current={current === "docs" ? "page" : undefined}
              className="text-sm"
            >
              <span>{t("docs")}</span>
              {current === "docs" ? (
                <CheckIcon size={16} className="ml-auto" aria-hidden />
              ) : null}
            </DropdownMenu.LinkItem>
            <DropdownMenu.LinkItem
              href={apiHref(locale)}
              icon={BracketsCurlyIcon}
              closeOnClick
              aria-current={current === "api" ? "page" : undefined}
              className="text-sm"
            >
              <span>{api("title")}</span>
              {current === "api" ? (
                <CheckIcon size={16} className="ml-auto" aria-hidden />
              ) : null}
            </DropdownMenu.LinkItem>
            <DropdownMenu.LinkItem
              href={rustApiHref(locale)}
              icon={CodeIcon}
              closeOnClick
              className="text-sm"
            >
              <span>{docs("rustApi.label")}</span>
            </DropdownMenu.LinkItem>
            {showCompanion ? (
              <>
                <DropdownMenu.Separator />
                <DropdownMenu.Group>
                  <DropdownMenu.Label className="text-sm font-medium text-kumo-subtle">
                    {t("device")}
                  </DropdownMenu.Label>
                  <DropdownMenu.LinkItem
                    href={companionSettingsHref(locale)}
                    icon={GearIcon}
                    closeOnClick
                    aria-current={current === "settings" ? "page" : undefined}
                    className="text-sm"
                    onClick={(event) =>
                      activateInPlace(event, onSelect?.settings)
                    }
                  >
                    <span>{companion("settings")}</span>
                    {current === "settings" ? (
                      <CheckIcon size={16} className="ml-auto" aria-hidden />
                    ) : null}
                  </DropdownMenu.LinkItem>
                  <DropdownMenu.LinkItem
                    href={companionLogsHref(locale)}
                    icon={ListBulletsIcon}
                    closeOnClick
                    aria-current={current === "logs" ? "page" : undefined}
                    className="text-sm"
                    onClick={(event) => activateInPlace(event, onSelect?.logs)}
                  >
                    <span>{companion("logs")}</span>
                    {current === "logs" ? (
                      <CheckIcon size={16} className="ml-auto" aria-hidden />
                    ) : null}
                  </DropdownMenu.LinkItem>
                  <DropdownMenu.LinkItem
                    href={companionOtaHref(locale)}
                    icon={ArrowsClockwiseIcon}
                    closeOnClick
                    aria-current={current === "ota" ? "page" : undefined}
                    className="text-sm"
                    onClick={(event) => activateInPlace(event, onSelect?.ota)}
                  >
                    <span>{ota("title")}</span>
                    {current === "ota" ? (
                      <CheckIcon size={16} className="ml-auto" aria-hidden />
                    ) : null}
                  </DropdownMenu.LinkItem>
                </DropdownMenu.Group>
              </>
            ) : null}
          </DropdownMenu.Popup>
        </DropdownMenu.Positioner>
      </DropdownMenu.Portal>
    </DropdownMenu>
  );
}
