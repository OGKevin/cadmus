import type { FieldFilter, LogLine, LogSeverity } from "./companion";
import {
  LOG_LEVELS,
  describeLogLine,
  fieldValues,
  targetTree,
  type TargetNode,
} from "./companion-logs";

/** Names the search box can complete, from the device's summary and the loaded lines. */
export type SearchNames = {
  levels: { level: LogSeverity; lines: number }[];
  /** Log targets with their parents, as `targetTree` returns them. */
  targets: TargetNode[];
  fields: { key: string; lines: number }[];
  /** Values of each Log field on the loaded lines, with their line counts. */
  values: Map<string, Map<string, number>>;
};

/** The names on the loaded lines alone, for a log without a summary. */
export function loadedNames(lines: LogLine[]): SearchNames {
  const levels = new Map<string, number>();
  const targets = new Map<string, number>();
  for (const line of lines) {
    const row = describeLogLine(line.text);
    if (!row) continue;
    const level = row.level.toLowerCase();
    levels.set(level, (levels.get(level) ?? 0) + 1);
    targets.set(row.target, (targets.get(row.target) ?? 0) + 1);
  }
  const values = fieldValues(lines);
  return {
    levels: LOG_LEVELS.map((level) => ({
      level,
      lines: levels.get(level) ?? 0,
    })),
    targets: targetTree(
      [...targets].map(([target, count]) => ({ target, lines: count })),
    ),
    fields: [...values].map(([key, counts]) => ({
      key,
      lines: [...counts.values()].reduce((sum, count) => sum + count, 0),
    })),
    values,
  };
}

export type SearchAction =
  | { kind: "text"; text: string }
  | { kind: "level"; level: LogSeverity }
  | { kind: "target"; target: string; hidden: boolean }
  | { kind: "field"; filter: FieldFilter }
  | { kind: "complete"; input: string };

export type Suggestion = {
  /** Stable and unique within one list. */
  id: string;
  action: SearchAction;
  /** Lines the suggestion covers, when known. */
  lines: number | null;
};

export const MAX_VALUE_SUGGESTIONS = 8;

type Candidate =
  | { kind: "level"; level: LogSeverity; lines: number }
  | { kind: "target"; value: string; lines: number }
  | { kind: "field"; value: string; lines: number };

function compareText(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

function containsCI(value: string, needle: string): boolean {
  return value.toLowerCase().includes(needle.toLowerCase());
}

function candidateValue(candidate: Candidate): string {
  return candidate.kind === "level" ? candidate.level : candidate.value;
}

/** How well a name fits the typed part, best first; null when it does not. */
function nameRank(name: string, typed: string): number | null {
  const at = name.toLowerCase().indexOf(typed.toLowerCase());
  if (at < 0) return null;
  if (at > 0) return 2;
  return name.length === typed.length ? 0 : 1;
}

function textSuggestion(text: string): Suggestion {
  return { id: "text", action: { kind: "text", text }, lines: null };
}

function fieldsInNameOrder(
  names: SearchNames,
): { key: string; lines: number }[] {
  return names.fields
    .filter((field) => field.key !== "level" && field.key !== "target")
    .slice()
    .sort((a, b) => compareText(a.key, b.key));
}

/**
 * The targets to offer, plus the typed one when it is a parent that
 * `targetTree` leaves out because it has a single child.
 */
function targetCandidates(targets: TargetNode[], typed: string): Candidate[] {
  const candidates = targets.map(
    ({ value, lines }): Candidate => ({ kind: "target", value, lines }),
  );
  const below = targets.filter(({ value }) => value.startsWith(`${typed}::`));
  if (below.length > 0 && !targets.some(({ value }) => value === typed)) {
    const lines = Math.max(...below.map((node) => node.lines));
    candidates.push({ kind: "target", value: typed, lines });
  }
  return candidates;
}

/**
 * The Log target meant by `a::b`, `a::b::` or `a::b::*`. A target filter always
 * covers the targets below it, so all three are the same filter.
 */
function targetNamespace(typed: string): string {
  return typed.replace(/::\*?$/, "");
}

function valueSuggestion(
  key: string,
  candidate: Candidate,
  negated: boolean,
): Suggestion {
  const id = `value:${candidateValue(candidate)}`;
  if (candidate.kind === "level") {
    return {
      id,
      action: { kind: "level", level: candidate.level },
      lines: candidate.lines,
    };
  }
  if (candidate.kind === "target") {
    return {
      id,
      action: { kind: "target", target: candidate.value, hidden: negated },
      lines: candidate.lines,
    };
  }
  return {
    id,
    action: {
      kind: "field",
      filter: {
        key,
        match: negated ? "isNot" : "is",
        value: candidate.value,
      },
    },
    lines: candidate.lines,
  };
}

/**
 * Suggestions for the typed input, the one that Enter applies first. A leading
 * `-` and `!=` both hide the matching lines.
 */
export function suggest(input: string, names: SearchNames): Suggestion[] {
  const typed = input.trim();
  const sign = typed.startsWith("-") ? "-" : "";
  const rest = typed.slice(sign.length);
  const separator = rest.indexOf("=");
  const typedName = separator === -1 ? rest : rest.slice(0, separator);
  const operator = typedName.endsWith("!") ? "!=" : "=";
  const key = operator === "!=" ? typedName.slice(0, -1) : typedName;
  const negated = sign !== "" || operator === "!=";

  if (separator === -1) {
    const levelSum =
      names.levels.length > 0
        ? names.levels.reduce((sum, entry) => sum + entry.lines, 0)
        : null;
    const offered: { name: string; lines: number | null }[] = [
      ...(names.levels.length > 0 && !negated
        ? [{ name: "level", lines: levelSum }]
        : []),
      ...(names.targets.length > 0
        ? [{ name: "target", lines: levelSum }]
        : []),
      ...fieldsInNameOrder(names).map(({ key, lines }) => ({
        name: key,
        lines,
      })),
    ];
    const completions = offered
      .map((entry) => ({ ...entry, rank: nameRank(entry.name, key) }))
      .filter((entry) => entry.rank !== null)
      .sort((a, b) => (a.rank ?? 0) - (b.rank ?? 0))
      .map(
        ({ name, lines }): Suggestion => ({
          id: `complete:${name}`,
          action: { kind: "complete", input: `${sign}${name}${operator}` },
          lines,
        }),
      );
    return typed === "" ? completions : [textSuggestion(typed), ...completions];
  }

  if (negated && key === "level") {
    return typed !== "" ? [textSuggestion(typed)] : [];
  }

  const field = fieldsInNameOrder(names).find((entry) => entry.key === key);
  const isLevel = key === "level" && names.levels.length > 0;
  const isTarget = key === "target" && names.targets.length > 0;
  const typedValue = rest.slice(separator + 1);
  const value = isTarget ? targetNamespace(typedValue) : typedValue;

  if (isLevel || isTarget || field) {
    let candidates: Candidate[];
    if (isLevel) {
      candidates = names.levels.map((entry) => ({
        kind: "level",
        level: entry.level,
        lines: entry.lines,
      }));
    } else if (isTarget) {
      candidates = targetCandidates(names.targets, value);
    } else {
      const counts = names.values.get(key);
      candidates = counts
        ? [...counts].map(([entry, lines]) => ({
            kind: "field",
            value: entry,
            lines,
          }))
        : [];
    }

    const allValues = candidates.map(candidateValue);
    const known = candidates
      .filter((candidate) => containsCI(candidateValue(candidate), value))
      .sort(
        (a, b) =>
          b.lines - a.lines ||
          compareText(candidateValue(a), candidateValue(b)),
      );
    const exactIndex = known.findIndex(
      (candidate) => candidateValue(candidate) === value,
    );
    if (exactIndex > 0) {
      const [exact] = known.splice(exactIndex, 1);
      known.unshift(exact);
    }

    const out = known
      .slice(0, MAX_VALUE_SUGGESTIONS)
      .map((candidate) => valueSuggestion(key, candidate, negated));

    if (value !== "" && !allValues.includes(value)) {
      if (isTarget) {
        out.push({
          id: "exact",
          action: { kind: "target", target: value, hidden: negated },
          lines: null,
        });
      } else if (!isLevel) {
        out.unshift({
          id: "exact",
          action: {
            kind: "field",
            filter: { key, match: negated ? "isNot" : "is", value },
          },
          lines: null,
        });
      }
    }

    if (value === "" && !negated && field) {
      out.push({
        id: "present",
        action: {
          kind: "field",
          filter: { key, match: "present", value: "" },
        },
        lines: field.lines,
      });
    }

    if (value !== "") out.push(textSuggestion(typed));
    return out;
  }

  const out: Suggestion[] = [];
  if (typed !== "") out.push(textSuggestion(typed));
  if (
    key !== "" &&
    key !== "target" &&
    value !== "" &&
    (names.levels.length > 0 || names.fields.length > 0)
  ) {
    out.push({
      id: "field-filter",
      action: {
        kind: "field",
        filter: { key, match: negated ? "isNot" : "is", value },
      },
      lines: null,
    });
  }
  return out;
}

/** The Log field that made a line match `text` when its message does not contain it. */
export function matchedField<F extends { key: string; value: string }>(
  message: string,
  fields: readonly F[],
  text: string,
): F | undefined {
  const needle = text.trim().toLowerCase();
  if (!needle || message.toLowerCase().includes(needle)) return undefined;
  return fields.find((field) => field.value.toLowerCase().includes(needle));
}
