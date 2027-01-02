import type { LogLine, LogPage, LogSeverity } from "./companion";

export const LOG_LEVELS: LogSeverity[] = [
  "trace",
  "debug",
  "info",
  "warn",
  "error",
];
/** Lines a load has to gather before it stops scanning. */
export const LOG_PAGE_LIMIT = 200;

/** Lines asked for in one read. */
export const LOG_READ_LINES = 500;

/**
 * Most line text the viewer keeps loaded, so scrolling back over it needs no
 * new read. This is about 500 MB of browser memory: a loaded line with its
 * parsed row takes about 3 times its text. The factor is an estimate, as a
 * page cannot reliably read its own memory use. Only kept text counts, so a
 * scan that finds no match uses none of the budget.
 */
export const MAX_LOADED_TEXT = Math.floor(500_000_000 / 3);

export type LogWindowPage = {
  page: LogPage;
  olderCursor: number | null;
  newerCursor: number | null;
  /** Total length of the text of `page.lines`. */
  textSize: number;
};

export type LogWindow = {
  pages: LogWindowPage[];
};

export function backwardPage(page: LogPage): LogWindowPage {
  const next = page.partial
    ? page.scannedTo
    : page.lines.length === 0
      ? 0
      : page.start;
  return {
    page,
    olderCursor: next === 0 ? null : next,
    newerCursor: page.end >= page.size ? null : page.end,
    textSize: textSizeOf(page.lines),
  };
}

export function forwardPage(page: LogPage): LogWindowPage {
  const next = page.partial
    ? page.scannedTo
    : page.lines.length === 0
      ? page.size
      : page.end;
  return {
    page,
    olderCursor: page.start === 0 ? null : page.start,
    newerCursor: next >= page.size ? null : next,
    textSize: textSizeOf(page.lines),
  };
}

export function startWindow(entry: LogWindowPage): LogWindow {
  return { pages: [entry] };
}

function textSizeOf(lines: LogLine[]): number {
  let size = 0;
  for (const line of lines) size += line.text.length;
  return size;
}

function windowTextSize(pages: LogWindowPage[]): number {
  let size = 0;
  for (const entry of pages) size += entry.textSize;
  return size;
}

function trimTail(pages: LogWindowPage[]): LogWindowPage[] {
  const next = [...pages];
  let size = windowTextSize(next);
  while (next.length > 1 && size > MAX_LOADED_TEXT) {
    size -= next.pop()?.textSize ?? 0;
  }
  return next;
}

function trimHead(pages: LogWindowPage[]): LogWindowPage[] {
  const next = [...pages];
  let size = windowTextSize(next);
  while (next.length > 1 && size > MAX_LOADED_TEXT) {
    size -= next.shift()?.textSize ?? 0;
  }
  return next;
}

/** An empty backward page adds only the cursor to scan on from. */
function mergeBackward(
  edge: LogWindowPage,
  entry: LogWindowPage,
): LogWindowPage {
  return {
    page: {
      ...edge.page,
      start: entry.page.start,
      size: entry.page.size,
    },
    olderCursor: entry.olderCursor,
    newerCursor: edge.newerCursor,
    textSize: edge.textSize,
  };
}

/** An empty forward page adds only the cursor to scan on from. */
function mergeForward(
  edge: LogWindowPage,
  entry: LogWindowPage,
): LogWindowPage {
  return {
    page: {
      ...edge.page,
      end: entry.page.end,
      size: entry.page.size,
    },
    olderCursor: edge.olderCursor,
    newerCursor: entry.newerCursor,
    textSize: edge.textSize,
  };
}

export function prependPage(
  window: LogWindow,
  entry: LogWindowPage,
): LogWindow {
  const [edge, ...rest] = window.pages;
  const pages =
    edge !== undefined && entry.page.lines.length === 0
      ? [mergeBackward(edge, entry), ...rest]
      : [entry, ...window.pages];
  return { pages: trimTail(pages) };
}

export function appendPage(window: LogWindow, entry: LogWindowPage): LogWindow {
  const last = window.pages.at(-1);
  const pages =
    last !== undefined && entry.page.lines.length === 0
      ? [...window.pages.slice(0, -1), mergeForward(last, entry)]
      : [...window.pages, entry];
  return { pages: trimHead(pages) };
}

export function olderCursor(window: LogWindow): number | null {
  return window.pages[0]?.olderCursor ?? null;
}

export function newerCursor(window: LogWindow): number | null {
  return window.pages.at(-1)?.newerCursor ?? null;
}

export function windowLines(window: LogWindow): LogLine[] {
  return window.pages.flatMap((entry) => entry.page.lines);
}

export type TargetCount = { target: string; lines: number };

/** One choice of the Target picker: a target or one of its module prefixes. */
export type TargetNode = {
  value: string;
  lines: number;
};

/**
 * The Target picker's tree, built from the exact targets of a log.
 *
 * A target is the module that wrote the line, and the device keeps a line
 * when its target equals a picked value or continues it with `::`, so every
 * entry also selects the lines of the targets below it. That is why the picker
 * offers each target together with its module prefixes: a prefix carries the
 * added-up count of its descendants, and path order puts it directly above
 * them.
 *
 * A prefix with a single child and no lines of its own adds nothing to the
 * tree, so it is left out.
 */
export function targetTree(targets: TargetCount[]): TargetNode[] {
  const totals = new Map<string, number>();
  const children = new Map<string, Set<string>>();
  for (const { target, lines } of targets) {
    if (!target) continue;
    const parts = target.split("::");
    for (let depth = 1; depth <= parts.length; depth += 1) {
      const value = parts.slice(0, depth).join("::");
      totals.set(value, (totals.get(value) ?? 0) + lines);
      if (depth > 1) {
        const parent = parts.slice(0, depth - 1).join("::");
        const siblings = children.get(parent) ?? new Set<string>();
        siblings.add(value);
        children.set(parent, siblings);
      }
    }
  }
  const nodes: TargetNode[] = [];
  for (const [value, lines] of totals) {
    const kids = children.get(value);
    if (kids?.size === 1 && lines === totals.get([...kids][0])) continue;
    nodes.push({ value, lines });
  }
  return nodes.sort((a, b) => compareTargetPaths(a.value, b.value));
}

/**
 * Path order with `::` below every other character, so a target sits directly
 * above its sub-targets: `a`, `a::b`, `a1`.
 */
function compareTargetPaths(a: string, b: string): number {
  const left = a.replaceAll("::", "\u0000");
  const right = b.replaceAll("::", "\u0000");
  return left < right ? -1 : left > right ? 1 : 0;
}

/**
 * Copies `text` to the clipboard.
 *
 * The Companion page is often served over plain HTTP on the LAN, where the
 * page is not a secure context and the async Clipboard API is missing. A
 * hidden textarea and the legacy copy command cover that case.
 */
export async function copyText(text: string): Promise<boolean> {
  if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
    const copied = await navigator.clipboard
      .writeText(text)
      .then(() => true)
      .catch(() => false);
    if (copied) return true;
  }
  return copyWithTextarea(text);
}

/**
 * The legacy copy command, which is the only clipboard writer a page that is
 * not a secure context can use.
 */
function copyWithTextarea(text: string): boolean {
  if (typeof document === "undefined") return false;
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.top = "0";
  area.style.left = "-9999px";
  document.body.append(area);
  area.select();
  area.setSelectionRange(0, text.length);
  try {
    return document.execCommand("copy");
  } catch {
    return false;
  } finally {
    area.remove();
  }
}

/**
 * Offsets of the loaded lines between `from` and `to`, both ends included, in
 * file order.
 *
 * The window holds every loaded line, not only the rendered ones, so a range
 * spans lines the virtualizer has not mounted. An offset outside the window
 * yields no range.
 */
export function offsetRange(
  lines: { offset: number }[],
  from: number,
  to: number,
): number[] {
  const start = lines.findIndex((line) => line.offset === from);
  const end = lines.findIndex((line) => line.offset === to);
  if (start < 0 || end < 0) return [];
  const [first, last] = start <= end ? [start, end] : [end, start];
  return lines.slice(first, last + 1).map((line) => line.offset);
}

export type LogField = { key: string; value: string };

export type JsonRow = {
  level: string;
  timestamp: string;
  target: string;
  message: string;
  fields: LogField[];
};

type JsonParseContext = { source?: string };

type JsonWithSource = {
  parse(
    text: string,
    reviver?: (
      key: string,
      value: unknown,
      context?: JsonParseContext,
    ) => unknown,
  ): unknown;
  rawJSON?: (text: string) => unknown;
};

/**
 * Parses a log line, keeping each number as its source text so re-serializing
 * reproduces it as written (`1.0`, long integers).
 */
function parseLogJson(line: string): unknown {
  const json = JSON as unknown as JsonWithSource;
  const raw = json.rawJSON?.bind(json);
  if (!raw) return JSON.parse(line);
  return json.parse(line, (_key, value, context) => {
    if (typeof value === "number" && context?.source !== undefined) {
      return raw(context.source);
    }
    return value;
  });
}

function textOf(value: unknown): string {
  return typeof value === "string" ? value : "";
}

/**
 * The text of a number as the line has it. Only browsers without
 * `JSON.rawJSON` need this: there a parsed `1.0` has already become `1`.
 */
function numberText(line: string, key: string, value: number): string {
  const name = `${JSON.stringify(key)}:`;
  for (let at = line.indexOf(name); at >= 0; at = line.indexOf(name, at + 1)) {
    const text = /^-?[\d.eE+-]+/.exec(line.slice(at + name.length))?.[0];
    if (text !== undefined && Number(text) === value) return text;
  }
  return String(value);
}

function fieldValueOf(line: string, key: string, value: unknown): string {
  if (typeof value === "string") return value;
  if (typeof value === "number") return numberText(line, key, value);
  return JSON.stringify(value);
}

/** Whether a parsed value is a JSON object, not an array or a kept number. */
function isJsonObject(value: unknown): value is object {
  return (
    typeof value === "object" &&
    value !== null &&
    Object.getPrototypeOf(value) === Object.prototype
  );
}

/** A JSON log line, indented for reading. */
export function prettyLogLine(line: string): string {
  return JSON.stringify(parseLogJson(line), null, 2);
}

const logRows = new WeakMap<LogLine, JsonRow | null>();

/**
 * `describeLogLine` for a loaded line, parsed once for as long as the line
 * stays loaded. Every page load and scroll reads the rows again.
 */
export function logRow(line: LogLine): JsonRow | null {
  let row = logRows.get(line);
  if (row === undefined) {
    row = describeLogLine(line.text);
    logRows.set(line, row);
  }
  return row;
}

export function describeLogLine(line: string): JsonRow | null {
  let parsed: unknown;
  try {
    parsed = parseLogJson(line);
  } catch {
    return null;
  }
  if (!isJsonObject(parsed)) return null;
  const fields =
    "fields" in parsed && isJsonObject(parsed.fields) ? parsed.fields : null;
  const message =
    (fields && "message" in fields ? textOf(fields.message) : "") ||
    ("message" in parsed ? textOf(parsed.message) : "");
  const logFields: LogField[] = [];
  if (fields) {
    for (const [key, value] of Object.entries(fields)) {
      if (key !== "message")
        logFields.push({ key, value: fieldValueOf(line, key, value) });
    }
  }
  return {
    level: "level" in parsed ? textOf(parsed.level) : "",
    timestamp: "timestamp" in parsed ? textOf(parsed.timestamp) : "",
    target: "target" in parsed ? textOf(parsed.target) : "",
    message,
    fields: logFields,
  };
}

export function shortTarget(target: string): string {
  return target.split("::").slice(-2).join("::");
}

export function fieldValues(
  lines: LogLine[],
): Map<string, Map<string, number>> {
  const values = new Map<string, Map<string, number>>();
  for (const line of lines) {
    const row = logRow(line);
    if (!row) continue;
    for (const field of row.fields) {
      let counts = values.get(field.key);
      if (!counts) {
        counts = new Map();
        values.set(field.key, counts);
      }
      counts.set(field.value, (counts.get(field.value) ?? 0) + 1);
    }
  }
  return values;
}

export const MAX_COLUMN_CHARS = 36;

export function columnChars(key: string, values: Iterable<string>): number {
  let width = key.length + 3;
  for (const value of values) {
    width = Math.max(width, value.length + 2);
  }
  return Math.min(width, MAX_COLUMN_CHARS);
}

function pad2(value: number): string {
  return String(value).padStart(2, "0");
}

function timeOf(date: Date): string {
  return `${pad2(date.getHours())}:${pad2(date.getMinutes())}:${pad2(
    date.getSeconds(),
  )}`;
}

/**
 * Wall-clock time for the Current run snapshot label, always `HH:MM:SS` in the
 * local time zone so the label reads the same on every device.
 */
export function formatSnapshotTime(date: Date): string {
  return timeOf(date);
}

export function formatLogDatetime(timestamp: string): string {
  const date = new Date(timestamp);
  if (Number.isNaN(date.getTime())) return timestamp;
  const year = String(date.getFullYear()).padStart(4, "0");
  return `${year}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())} ${timeOf(date)}`;
}

export function formatLogTime(timestamp: string): string {
  const date = new Date(timestamp);
  if (Number.isNaN(date.getTime())) return timestamp;
  return timeOf(date);
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}

export function isAbort(error: unknown): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "name" in error &&
    error.name === "AbortError"
  );
}
