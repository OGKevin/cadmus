"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { DropdownMenu } from "@cloudflare/kumo/components/dropdown";
import { useTranslations } from "next-intl";
import type { LogSeverity, LogSummary } from "@/lib/companion";
import { LOG_LEVELS } from "@/lib/companion-logs";
import { LEVEL_PRESSED, LEVEL_TEXT } from "./levels";

const LEVELS = [...LOG_LEVELS].reverse();

export function LevelControls({
  selected,
  counts,
  onToggle,
}: {
  selected: LogSeverity[];
  counts: LogSummary["levels"];
  onToggle: (level: LogSeverity) => void;
}) {
  const t = useTranslations("companion");
  const lines = new Map(counts.map((entry) => [entry.level, entry.lines]));
  const label =
    selected.length > 0
      ? t("logsLevelsChosen", { count: selected.length })
      : t("logsLevels");

  return (
    <>
      <div className="hidden items-center gap-0.5 @3xl:flex">
        {LEVELS.map((level) => {
          const pressed = selected.includes(level);
          return (
            <Button
              key={level}
              type="button"
              size="sm"
              variant="ghost"
              aria-pressed={pressed}
              className={pressed ? LEVEL_PRESSED[level] : undefined}
              onClick={() => onToggle(level)}
            >
              <span className={LEVEL_TEXT[level]}>{level}</span>
              <span className="text-xs text-kumo-subtle tabular-nums">
                {lines.get(level) ?? 0}
              </span>
            </Button>
          );
        })}
      </div>
      <div className="@3xl:hidden">
        <DropdownMenu>
          <DropdownMenu.Trigger
            render={
              <Button type="button" size="sm" variant="ghost">
                {label}
              </Button>
            }
          />
          <DropdownMenu.Content align="start">
            {LEVELS.map((level) => (
              <DropdownMenu.CheckboxItem
                key={level}
                checked={selected.includes(level)}
                onCheckedChange={() => onToggle(level)}
              >
                {level} ({lines.get(level) ?? 0})
              </DropdownMenu.CheckboxItem>
            ))}
          </DropdownMenu.Content>
        </DropdownMenu>
      </div>
    </>
  );
}
