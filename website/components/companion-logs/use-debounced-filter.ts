"use client";

import { useEffect, useState } from "react";
import type { LogFilter, LogSeverity } from "@/lib/companion";
import { sameFilter } from "@/lib/companion-logs";

/**
 * Quiet time after a level toggle or target pick before the filter is applied,
 * so a burst of picks reads the log once.
 */
const FILTER_DEBOUNCE_MS = 500;

function sameSelection(
  applied: LogFilter,
  nextLevels: Set<LogSeverity>,
  nextTargets: string[],
): boolean {
  return (
    applied.levels.length === nextLevels.size &&
    applied.levels.every((level) => nextLevels.has(level)) &&
    applied.targets.length === nextTargets.length &&
    applied.targets.every((target) => nextTargets.includes(target))
  );
}

/**
 * The filter the log is read with. Level and target picks are drafts that
 * apply after a quiet time; the text draft applies on blur or Enter.
 */
export function useDebouncedFilter() {
  const [levels, setLevels] = useState<Set<LogSeverity>>(new Set());
  const [targets, setTargets] = useState<string[]>([]);
  const [text, setText] = useState("");
  const [filter, setFilter] = useState<LogFilter>({
    levels: [],
    targets: [],
    text: "",
  });

  useEffect(() => {
    if (sameSelection(filter, levels, targets)) return;
    const nextLevels = [...levels].sort();
    const nextTargets = [...targets];
    const timer = window.setTimeout(() => {
      setFilter((current) => ({
        levels: nextLevels,
        targets: nextTargets,
        text: current.text,
      }));
    }, FILTER_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [filter, levels, targets]);

  function applyText() {
    setFilter((current) => {
      const next = { ...current, text };
      return sameFilter(current, next) ? current : next;
    });
  }

  function toggleLevel(level: LogSeverity) {
    setLevels((current) => {
      const next = new Set(current);
      if (next.has(level)) next.delete(level);
      else next.add(level);
      return next;
    });
  }

  return {
    filter,
    levels,
    toggleLevel,
    targets,
    setTargets,
    text,
    setText,
    applyText,
  };
}
