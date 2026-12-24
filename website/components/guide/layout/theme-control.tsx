"use client";

import { Monitor, Moon, Sun } from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import { useTheme } from "next-themes";
import {
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

type ThemeValue = "light" | "dark" | "system";

const OPTIONS: readonly ThemeValue[] = ["light", "dark", "system"];
const ICONS = { light: Sun, dark: Moon, system: Monitor } as const;

const noSubscription = () => () => {};

export function ThemeDesktopControl() {
  const t = useTranslations("guide.theme");
  const { theme, setTheme } = useTheme();
  const mounted = useSyncExternalStore(
    noSubscription,
    () => true,
    () => false,
  );
  const selected: ThemeValue =
    mounted && (theme === "light" || theme === "dark") ? theme : "system";

  return (
    <div
      role="group"
      aria-label={t("change")}
      className="guide-theme-desktop inline-flex shrink-0 items-center gap-0.5 rounded-lg border border-kumo-line bg-kumo-base p-0.5"
    >
      {OPTIONS.map((value) => {
        const Icon = ICONS[value];
        return (
          <button
            key={value}
            type="button"
            aria-label={t(value)}
            aria-pressed={selected === value}
            data-theme-option={value}
            onClick={() => setTheme(value)}
            className={`inline-flex size-7 items-center justify-center rounded-md hover:bg-kumo-tint ${
              selected === value
                ? "bg-kumo-tint text-kumo-link"
                : "text-kumo-subtle"
            }`}
          >
            <Icon size={17} weight="duotone" aria-hidden />
          </button>
        );
      })}
    </div>
  );
}

export function ThemePhoneMenu() {
  const t = useTranslations("guide.theme");
  const { theme, setTheme } = useTheme();
  const mounted = useSyncExternalStore(
    noSubscription,
    () => true,
    () => false,
  );
  const [open, setOpen] = useState(false);
  const menuId = useId();
  const containerRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const selected: ThemeValue =
    mounted && (theme === "light" || theme === "dark") ? theme : "system";
  const Icon = ICONS[selected];

  useEffect(() => {
    if (!open) return;
    function onPointerDown(event: PointerEvent) {
      if (
        containerRef.current &&
        !containerRef.current.contains(event.target as Node)
      ) {
        setOpen(false);
      }
    }
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setOpen(false);
        triggerRef.current?.focus();
      }
    }
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  return (
    <div ref={containerRef} className="relative shrink-0">
      <button
        ref={triggerRef}
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={menuId}
        aria-label={t("change")}
        onClick={() => setOpen((value) => !value)}
        className="guide-theme-trigger inline-flex size-9 items-center justify-center rounded-lg border border-kumo-line bg-kumo-base text-kumo-default hover:bg-kumo-tint"
      >
        <Icon size={20} weight="duotone" aria-hidden />
      </button>
      {open ? (
        <ul
          id={menuId}
          role="menu"
          aria-label={t("change")}
          className="absolute right-0 z-10 mt-2 min-w-36 overflow-hidden rounded-lg border border-kumo-line bg-kumo-base py-1 shadow-lg"
        >
          {OPTIONS.map((value) => {
            const OptionIcon = ICONS[value];
            return (
              <li key={value} role="none">
                <button
                  type="button"
                  role="menuitemradio"
                  aria-checked={selected === value}
                  data-theme-option={value}
                  onClick={() => {
                    setTheme(value);
                    setOpen(false);
                  }}
                  className="flex w-full items-center gap-2 px-3 py-2 text-sm hover:bg-kumo-tint"
                >
                  <OptionIcon size={18} weight="duotone" aria-hidden />
                  {t(value)}
                  {selected === value ? (
                    <span
                      aria-hidden
                      className="ms-auto size-2 rounded-full bg-kumo-link"
                    />
                  ) : null}
                </button>
              </li>
            );
          })}
        </ul>
      ) : null}
    </div>
  );
}

export function ThemeControl() {
  return (
    <>
      <div className="guide-theme-desktop-slot hidden md:block">
        <ThemeDesktopControl />
      </div>
      <div className="guide-theme-menu-slot md:hidden">
        <ThemePhoneMenu />
      </div>
    </>
  );
}
