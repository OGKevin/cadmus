import type { FieldFilter, LogFilter, LogSeverity } from "./companion";
import { LOG_LEVELS } from "./companion-logs";
import type { SearchAction } from "./log-search";

export const NO_FILTER: LogFilter = {
  levels: [],
  targets: [],
  hiddenTargets: [],
  fields: [],
  text: "",
};

export type FilterAction = Exclude<SearchAction, { kind: "complete" }>;

export type AppliedFilter = {
  id: string;
  action: FilterAction;
  hides: boolean;
  rest: LogFilter;
};

function sameField(a: FieldFilter, b: FieldFilter): boolean {
  return a.key === b.key && a.match === b.match && a.value === b.value;
}

function contradicts(incoming: FieldFilter, existing: FieldFilter): boolean {
  if (incoming.key !== existing.key) return false;
  if (incoming.match === "present") return existing.match === "is";
  if (incoming.match === "is") {
    if (existing.match === "present") return true;
    return existing.match === "isNot" && existing.value === incoming.value;
  }
  return existing.match === "is" && existing.value === incoming.value;
}

function applyField(filter: LogFilter, incoming: FieldFilter): LogFilter {
  const fields: FieldFilter[] = [];
  let changed = false;
  for (const field of filter.fields) {
    if (contradicts(incoming, field)) {
      changed = true;
      continue;
    }
    fields.push(field);
  }
  if (fields.some((field) => sameField(field, incoming))) {
    return changed ? { ...filter, fields } : filter;
  }
  fields.push(incoming);
  return { ...filter, fields };
}

function sortedLevels(levels: LogSeverity[]): LogSeverity[] {
  return [...levels].sort(
    (a, b) => LOG_LEVELS.indexOf(a) - LOG_LEVELS.indexOf(b),
  );
}

function applyTarget(
  filter: LogFilter,
  target: string,
  hidden: boolean,
): LogFilter {
  const addList = hidden ? filter.hiddenTargets : filter.targets;
  const removeList = hidden ? filter.targets : filter.hiddenTargets;
  const has = addList.includes(target);
  const removeIndex = removeList.indexOf(target);
  if (has && removeIndex === -1) return filter;
  const nextAdd = has ? addList : [...addList, target];
  const nextRemove =
    removeIndex === -1
      ? removeList
      : removeList.filter((_, index) => index !== removeIndex);
  return hidden
    ? { ...filter, targets: nextRemove, hiddenTargets: nextAdd }
    : { ...filter, targets: nextAdd, hiddenTargets: nextRemove };
}

export function applyFilter(
  filter: LogFilter,
  action: FilterAction,
): LogFilter {
  switch (action.kind) {
    case "text": {
      const text = action.text.trim();
      return text === filter.text ? filter : { ...filter, text };
    }
    case "level":
      if (filter.levels.includes(action.level)) return filter;
      return {
        ...filter,
        levels: sortedLevels([...filter.levels, action.level]),
      };
    case "target":
      return applyTarget(filter, action.target, action.hidden);
    case "field":
      return applyField(filter, action.filter);
  }
}

export function toggleLevel(filter: LogFilter, level: LogSeverity): LogFilter {
  const levels = filter.levels.includes(level)
    ? filter.levels.filter((item) => item !== level)
    : sortedLevels([...filter.levels, level]);
  return { ...filter, levels };
}

function withoutAt<T>(items: T[], index: number): T[] {
  return items.filter((_, current) => current !== index);
}

export function appliedFilters(filter: LogFilter): AppliedFilter[] {
  const applied: AppliedFilter[] = [];
  if (filter.text !== "") {
    applied.push({
      id: "text",
      action: { kind: "text", text: filter.text },
      hides: false,
      rest: { ...filter, text: "" },
    });
  }
  filter.targets.forEach((target, index) => {
    applied.push({
      id: `target:${JSON.stringify(target)}`,
      action: { kind: "target", target, hidden: false },
      hides: false,
      rest: { ...filter, targets: withoutAt(filter.targets, index) },
    });
  });
  filter.hiddenTargets.forEach((target, index) => {
    applied.push({
      id: `hidden:${JSON.stringify(target)}`,
      action: { kind: "target", target, hidden: true },
      hides: true,
      rest: {
        ...filter,
        hiddenTargets: withoutAt(filter.hiddenTargets, index),
      },
    });
  });
  filter.fields.forEach((field, index) => {
    applied.push({
      id: `field:${JSON.stringify([field.key, field.match, field.value])}`,
      action: { kind: "field", filter: field },
      hides: field.match === "isNot",
      rest: { ...filter, fields: withoutAt(filter.fields, index) },
    });
  });
  return applied;
}
