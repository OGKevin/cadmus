"use client";

import { useTranslations } from "next-intl";
import type { FilterAction } from "@/lib/log-filter";

/** Longest value in the names of buttons, menu entries and tooltips. */
export const SHORT_VALUE_CHARS = 40;

function cut(value: string, max: number): string {
  return value.length > max ? `${value.slice(0, max)}…` : value;
}

/** Labels a filter, with its value cut to `max` characters. */
export function useFilterLabel(): (
  action: FilterAction,
  max?: number,
) => string {
  const t = useTranslations("companion");
  return (action, max = Number.POSITIVE_INFINITY) => {
    switch (action.kind) {
      case "text":
        return t("logsSearchText", { text: cut(action.text, max) });
      case "level":
        return `level = ${action.level}`;
      case "target":
        return `target ${action.hidden ? "≠" : "="} ${cut(action.target, max)}`;
      case "field":
        switch (action.filter.match) {
          case "present":
            return t("logsPresent", { name: action.filter.key });
          case "is":
            return `${action.filter.key} = ${cut(action.filter.value, max)}`;
          case "isNot":
            return `${action.filter.key} ≠ ${cut(action.filter.value, max)}`;
        }
    }
  };
}
