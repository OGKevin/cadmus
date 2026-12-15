"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Combobox } from "@cloudflare/kumo/components/combobox";
import { Input } from "@cloudflare/kumo/components/input";
import { useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import type { LogSeverity, LogSummary } from "@/lib/companion";
import { LOG_LEVELS, filterTargetTree, targetTree } from "@/lib/companion-logs";
import { LEVEL_PRESSED, LEVEL_TEXT } from "./levels";

export function LogFilterBar({
  levels,
  onToggleLevel,
  targets,
  onTargetsChange,
  summaryTargets,
  text,
  onTextChange,
  onTextApply,
  locked,
}: {
  levels: Set<LogSeverity>;
  onToggleLevel: (level: LogSeverity) => void;
  targets: string[];
  onTargetsChange: (targets: string[]) => void;
  summaryTargets?: LogSummary["targets"];
  text: string;
  onTextChange: (text: string) => void;
  onTextApply: () => void;
  locked: boolean;
}) {
  const t = useTranslations("companion");
  const [targetQuery, setTargetQuery] = useState("");
  const tree = useMemo(
    () => targetTree(summaryTargets ?? []),
    [summaryTargets],
  );
  const selectedTargets = useMemo(
    () =>
      targets.map(
        (value) =>
          tree.find((node) => node.value === value) ?? { value, lines: 0 },
      ),
    [tree, targets],
  );
  const visibleTargets = useMemo(
    () => filterTargetTree(tree, targetQuery),
    [tree, targetQuery],
  );

  return (
    <div className="flex flex-wrap items-center gap-2">
      {LOG_LEVELS.map((level) => {
        const pressed = levels.has(level);
        return (
          <Button
            key={level}
            type="button"
            variant={pressed ? "ghost" : "secondary"}
            aria-pressed={pressed}
            disabled={locked}
            className={pressed ? LEVEL_PRESSED[level] : undefined}
            onClick={() => onToggleLevel(level)}
          >
            <span className={pressed ? LEVEL_TEXT[level] : undefined}>
              {level.toUpperCase()}
            </span>
          </Button>
        );
      })}
      <div inert={locked} aria-disabled={locked}>
        <Combobox
          multiple
          items={visibleTargets}
          value={selectedTargets}
          onValueChange={(value) =>
            onTargetsChange(value.map((node) => node.value))
          }
          onInputValueChange={setTargetQuery}
          itemToStringLabel={(item) => item.value}
          isItemEqualToValue={(a, b) => a.value === b.value}
          filter={() => true}
        >
          <Combobox.TriggerMultipleWithInput
            aria-label={t("logsTarget")}
            placeholder={t("logsTargetSearch")}
            value={selectedTargets}
            className="w-80"
            renderItem={(node) => (
              <Combobox.Chip
                key={node.value}
                removeLabel={t("logsRemoveTarget")}
                title={node.value}
              >
                {node.value}
              </Combobox.Chip>
            )}
          />
          <Combobox.Content>
            <Combobox.List>
              {(item) => (
                <Combobox.Item
                  key={item.value}
                  value={item}
                  disabled={locked}
                  aria-label={`${item.value} (${item.lines})`}
                >
                  <span className="flex items-baseline justify-between gap-2">
                    <span className="break-all">{item.value}</span>
                    <span className="text-kumo-muted text-xs">
                      {item.lines}
                    </span>
                  </span>
                </Combobox.Item>
              )}
            </Combobox.List>
            <Combobox.Empty>{t("logsTargetsEmpty")}</Combobox.Empty>
          </Combobox.Content>
        </Combobox>
      </div>
      <Input
        aria-label={t("logsText")}
        placeholder={t("logsText")}
        value={text}
        disabled={locked}
        onChange={(event) => onTextChange(event.target.value)}
        onBlur={onTextApply}
        onKeyDown={(event) => {
          if (event.key !== "Enter") return;
          event.preventDefault();
          onTextApply();
        }}
      />
    </div>
  );
}
