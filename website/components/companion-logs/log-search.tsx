"use client";

import { Autocomplete } from "@cloudflare/kumo/components/autocomplete";
import { useTranslations } from "next-intl";
import { useRef, useState } from "react";
import type { FilterAction } from "@/lib/log-filter";
import { type SearchNames, type Suggestion, suggest } from "@/lib/log-search";
import { useFilterLabel } from "./use-filter-label";

export function LogSearch({
  names,
  onApply,
}: {
  names: SearchNames;
  onApply: (action: FilterAction) => void;
}) {
  const t = useTranslations("companion");
  const label = useFilterLabel();
  const [input, setInput] = useState("");
  const [open, setOpen] = useState(false);
  const highlighted = useRef<Suggestion | undefined>(undefined);
  const suggestions = suggest(input, names);

  function pick({ action }: Suggestion) {
    if (action.kind === "complete") {
      setInput(action.input);
      setOpen(true);
      return;
    }
    onApply(action);
    setInput("");
    setOpen(false);
  }

  return (
    <Autocomplete
      items={suggestions}
      filter={null}
      autoHighlight
      openOnInputClick
      value={input}
      onValueChange={(value, details) => {
        if (details.reason !== "item-press") setInput(value);
      }}
      open={open && suggestions.length > 0}
      onOpenChange={(next, details) => {
        if (details.reason !== "item-press") setOpen(next);
      }}
      onItemHighlighted={(item: Suggestion | undefined) => {
        highlighted.current = item;
      }}
      itemToStringValue={() => ""}
    >
      <Autocomplete.InputGroup
        size="sm"
        aria-label={t("logsSearch")}
        placeholder={t("logsSearchHint")}
        className="w-full"
        onKeyDown={(event) => {
          if (event.key !== "Tab" || event.shiftKey || !open || !input) return;
          const completions = suggestions.filter(
            (entry) => entry.action.kind === "complete",
          );
          const completion =
            completions.find((entry) => entry.id === highlighted.current?.id) ??
            completions[0];
          if (!completion) return;
          event.preventDefault();
          pick(completion);
        }}
      />
      <Autocomplete.Content align="start">
        <Autocomplete.List>
          {(item: Suggestion) => (
            <Autocomplete.Item
              key={item.id}
              value={item}
              onClick={() => pick(item)}
            >
              <span className="flex items-baseline gap-4 font-mono text-sm">
                <span className="min-w-0 flex-1 truncate">
                  {item.action.kind === "complete"
                    ? item.action.input
                    : label(item.action)}
                </span>
                {item.lines === null ? null : (
                  <span className="text-kumo-subtle">
                    {t("logsLineCount", { count: item.lines })}
                  </span>
                )}
              </span>
            </Autocomplete.Item>
          )}
        </Autocomplete.List>
      </Autocomplete.Content>
    </Autocomplete>
  );
}
