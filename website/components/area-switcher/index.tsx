"use client";

import { DropdownMenu } from "@cloudflare/kumo/components/dropdown";
import {
  ArrowSquareOutIcon,
  ArrowsClockwiseIcon,
  BookOpenIcon,
  BooksIcon,
  BracketsCurlyIcon,
  CaretDownIcon,
  CheckIcon,
  CodeIcon,
  GearIcon,
  HouseIcon,
  InfoIcon,
  ListBulletsIcon,
  type Icon,
} from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import {
  apiHref,
  companionDictionariesHref,
  companionHref,
  companionLogsHref,
  companionOtaHref,
  companionSettingsHref,
  guideHref,
  homeHref,
  rustApiHref,
} from "@/lib/doc-hrefs";
import {
  checkDeviceForMenu,
  createOneShotDeviceCheck,
  type DeviceMenuCheck,
} from "@/lib/device-menu";

export type SiteArea =
  | "home"
  | "docs"
  | "api"
  | "companion"
  | "settings"
  | "logs"
  | "ota"
  | "dictionaries";

export type AreaSwitcherProps = {
  current: SiteArea;
  /** Opens a Companion page in place instead of following its link. */
  onSelect?: Partial<
    Record<
      "companion" | "settings" | "logs" | "ota" | "dictionaries",
      () => void
    >
  >;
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

function MenuEntry({
  icon,
  label,
  href,
  active = false,
  external = false,
  onSelect,
}: {
  icon: Icon;
  label: string;
  href: string;
  active?: boolean;
  external?: boolean;
  onSelect?: () => void;
}) {
  return (
    <DropdownMenu.LinkItem
      href={href}
      icon={icon}
      closeOnClick
      aria-current={active ? "page" : undefined}
      className="text-sm"
      onClick={(event) => activateInPlace(event, onSelect)}
    >
      <span>{label}</span>
      {active ? <CheckIcon size={16} className="ml-auto" aria-hidden /> : null}
      {external ? (
        <ArrowSquareOutIcon
          size={14}
          className="ml-auto text-kumo-subtle"
          aria-hidden
        />
      ) : null}
    </DropdownMenu.LinkItem>
  );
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
  const dictionaries = useTranslations("companion.dictionaries");
  const locale = useLocale();
  const [deviceServed, setDeviceServed] = useState(false);
  const localCheckRef = useRef<(() => Promise<boolean>) | null>(null);
  const connectedAtMountRef = useRef(deviceConnected);
  const showCompanion = deviceServed || deviceConnected;

  const labels: Record<SiteArea, string> = {
    home: t("menu"),
    docs: t("docs"),
    api: api("title"),
    companion: t("overview"),
    settings: companion("settings"),
    logs: companion("logs"),
    ota: ota("title"),
    dictionaries: dictionaries("title"),
  };
  const currentLabel = labels[current];

  useEffect(() => {
    if (connectedAtMountRef.current) return;
    const check = (localCheckRef.current ??=
      deviceCheck !== undefined
        ? createOneShotDeviceCheck(deviceCheck)
        : checkDeviceForMenu);
    let active = true;
    void check().then((served) => {
      if (active && served) setDeviceServed(true);
    });
    return () => {
      active = false;
    };
  }, [deviceCheck]);

  return (
    <DropdownMenu>
      <DropdownMenu.Trigger
        openOnHover
        delay={80}
        closeDelay={200}
        render={<button type="button" />}
        aria-label={
          current === "home" ? currentLabel : t("label", { area: currentLabel })
        }
        className="group flex h-8.5 max-w-full min-w-0 cursor-pointer items-center gap-1.5 rounded-lg px-2.5 text-sm font-semibold text-kumo-default hover:bg-kumo-tint data-popup-open:bg-kumo-tint focus:outline-hidden focus-visible:ring-2 focus-visible:ring-kumo-brand focus-visible:ring-inset"
      >
        <span className="min-w-0 truncate">{currentLabel}</span>
        <CaretDownIcon
          size={14}
          className="shrink-0 text-kumo-subtle"
          aria-hidden
        />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Positioner align="start" className="z-50">
          <DropdownMenu.Popup className="min-w-52">
            {current !== "home" && !showCompanion ? (
              <>
                <MenuEntry
                  icon={HouseIcon}
                  label={t("home")}
                  href={homeHref(locale)}
                />
                <DropdownMenu.Separator />
              </>
            ) : null}
            <MenuEntry
              icon={BookOpenIcon}
              label={t("docs")}
              href={guideHref(locale)}
              active={current === "docs"}
            />
            <MenuEntry
              icon={BracketsCurlyIcon}
              label={api("title")}
              href={apiHref(locale)}
              active={current === "api"}
            />
            <MenuEntry
              icon={CodeIcon}
              label={docs("rustApi.label")}
              href={rustApiHref(locale)}
              external
            />
            {showCompanion ? (
              <>
                <DropdownMenu.Separator />
                <DropdownMenu.Group>
                  <DropdownMenu.Label className="text-sm font-medium text-kumo-subtle">
                    {t("device")}
                  </DropdownMenu.Label>
                  <MenuEntry
                    icon={InfoIcon}
                    label={t("overview")}
                    href={companionHref(locale)}
                    active={current === "companion"}
                    onSelect={onSelect?.companion}
                  />
                  <MenuEntry
                    icon={GearIcon}
                    label={companion("settings")}
                    href={companionSettingsHref(locale)}
                    active={current === "settings"}
                    onSelect={onSelect?.settings}
                  />
                  <MenuEntry
                    icon={ListBulletsIcon}
                    label={companion("logs")}
                    href={companionLogsHref(locale)}
                    active={current === "logs"}
                    onSelect={onSelect?.logs}
                  />
                  <MenuEntry
                    icon={ArrowsClockwiseIcon}
                    label={ota("title")}
                    href={companionOtaHref(locale)}
                    active={current === "ota"}
                    onSelect={onSelect?.ota}
                  />
                  <MenuEntry
                    icon={BooksIcon}
                    label={dictionaries("title")}
                    href={companionDictionariesHref(locale)}
                    active={current === "dictionaries"}
                    onSelect={onSelect?.dictionaries}
                  />
                </DropdownMenu.Group>
              </>
            ) : null}
          </DropdownMenu.Popup>
        </DropdownMenu.Positioner>
      </DropdownMenu.Portal>
    </DropdownMenu>
  );
}
