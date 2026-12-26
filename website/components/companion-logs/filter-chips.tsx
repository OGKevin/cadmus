"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { XIcon } from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import { Badge } from "@/components/badge";
import type { LogFilter } from "@/lib/companion";
import { appliedFilters } from "@/lib/log-filter";
import { SHORT_VALUE_CHARS, useFilterLabel } from "./use-filter-label";

/** Longest value in the tooltip of a cut chip. */
const TITLE_VALUE_CHARS = 400;

export function FilterChips({
  filter,
  onChange,
}: {
  filter: LogFilter;
  onChange: (filter: LogFilter) => void;
}) {
  const t = useTranslations("companion");
  const label = useFilterLabel();
  const applied = appliedFilters(filter);
  if (applied.length === 0) return null;

  return (
    <div className="flex flex-wrap items-center gap-1 border-b border-kumo-line px-2 py-1">
      {applied.map((entry) => {
        const { action } = entry;
        const name = (max?: number) =>
          action.kind === "text"
            ? `"${action.text.slice(0, max)}"`
            : label(action, max);
        return (
          <Badge
            key={entry.id}
            variant={entry.hides ? "error" : "info"}
            className="max-w-full font-mono"
          >
            <span className="truncate" title={name(TITLE_VALUE_CHARS)}>
              {name()}
            </span>
            <Button
              size="xs"
              variant="ghost"
              shape="square"
              title={t("logsRemoveFilter", { filter: name(SHORT_VALUE_CHARS) })}
              icon={XIcon}
              onClick={() => onChange(entry.rest)}
            />
          </Badge>
        );
      })}
    </div>
  );
}
