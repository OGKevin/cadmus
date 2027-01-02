import assert from "node:assert/strict";
import { test } from "node:test";

import type { LogPage } from "./companion.ts";
import {
  appendPage,
  backwardPage,
  columnChars,
  copyText,
  describeLogLine,
  fieldValues,
  forwardPage,
  formatBytes,
  formatLogDatetime,
  formatLogTime,
  formatSnapshotTime,
  MAX_COLUMN_CHARS,
  MAX_LOADED_TEXT,
  newerCursor,
  offsetRange,
  olderCursor,
  prependPage,
  prettyLogLine,
  shortTarget,
  startWindow,
  targetTree,
  windowLines,
  type LogWindow,
} from "./companion-logs.ts";

function page(overrides: Partial<LogPage>): LogPage {
  return {
    lines: [],
    start: 0,
    end: 0,
    scannedTo: 0,
    size: 0,
    partial: false,
    ...overrides,
  };
}

const line = { offset: 10, text: "row", cutFrom: 0 };

test("backward complete page with lines continues from its start", () => {
  const entry = backwardPage(
    page({ lines: [line], start: 10, end: 40, scannedTo: 10, size: 100 }),
  );
  assert.equal(entry.olderCursor, 10);
  assert.equal(entry.newerCursor, 40);
});

test("backward page reaching file start has no older cursor", () => {
  const entry = backwardPage(
    page({ lines: [line], start: 0, end: 40, scannedTo: 0, size: 100 }),
  );
  assert.equal(entry.olderCursor, null);
});

test("backward partial page continues from scanned position", () => {
  const entry = backwardPage(
    page({
      lines: [line],
      start: 150,
      end: 200,
      scannedTo: 60,
      size: 300,
      partial: true,
    }),
  );
  assert.equal(entry.olderCursor, 60);
  assert.equal(entry.newerCursor, 200);
});

test("backward empty complete page reached the start", () => {
  const entry = backwardPage(page({ start: 50, end: 50, size: 100 }));
  assert.equal(entry.olderCursor, null);
});

test("backward page at end of file has no newer cursor", () => {
  const entry = backwardPage(
    page({ lines: [line], start: 10, end: 100, scannedTo: 10, size: 100 }),
  );
  assert.equal(entry.newerCursor, null);
});

test("forward complete page continues from its end", () => {
  const entry = forwardPage(
    page({ lines: [line], start: 0, end: 50, scannedTo: 50, size: 100 }),
  );
  assert.equal(entry.newerCursor, 50);
  assert.equal(entry.olderCursor, null);
});

test("forward partial page continues from scanned position", () => {
  const entry = forwardPage(
    page({
      lines: [line],
      start: 20,
      end: 40,
      scannedTo: 60,
      size: 100,
      partial: true,
    }),
  );
  assert.equal(entry.newerCursor, 60);
  assert.equal(entry.olderCursor, 20);
});

test("forward empty complete page reaches the end", () => {
  const entry = forwardPage(page({ start: 100, end: 100, size: 100 }));
  assert.equal(entry.newerCursor, null);
});

test("window cursors come from its edge pages", () => {
  const first = backwardPage(
    page({ lines: [line], start: 100, end: 200, scannedTo: 100, size: 300 }),
  );
  const last = forwardPage(
    page({ lines: [line], start: 200, end: 250, scannedTo: 250, size: 300 }),
  );
  const window = appendPage(startWindow(first), last);
  assert.equal(olderCursor(window), 100);
  assert.equal(newerCursor(window), 250);
});

const longText = "x".repeat(1_000_000);
const linesPerPage = 10;
const pageTextSize = linesPerPage * longText.length;
const pagesInBudget = Math.floor(MAX_LOADED_TEXT / pageTextSize);

function longPage(index: number): LogPage {
  const start = index * linesPerPage;
  return page({
    lines: Array.from({ length: linesPerPage }, (_, row) => ({
      offset: start + row,
      text: longText,
      cutFrom: 0,
    })),
    start,
    end: start + linesPerPage,
    scannedTo: start,
    size: 1_000_000,
  });
}

function loadedTextSize(window: LogWindow): number {
  return windowLines(window).reduce((size, row) => size + row.text.length, 0);
}

test("prepend keeps at most the loaded text budget", () => {
  const loads = pagesInBudget + 10;
  let window = startWindow(backwardPage(longPage(0)));
  for (let i = 1; i <= loads; i += 1) {
    window = prependPage(window, backwardPage(longPage(i)));
  }
  const size = loadedTextSize(window);
  assert.ok(size <= MAX_LOADED_TEXT);
  assert.ok(size + pageTextSize > MAX_LOADED_TEXT);
  assert.equal(windowLines(window)[0]?.offset, loads * linesPerPage);
  assert.equal(
    windowLines(window).at(-1)?.offset,
    (loads - pagesInBudget + 2) * linesPerPage - 1,
  );
});

test("append keeps at most the loaded text budget", () => {
  const loads = pagesInBudget + 10;
  let window = startWindow(forwardPage(longPage(0)));
  for (let i = 1; i <= loads; i += 1) {
    window = appendPage(window, forwardPage(longPage(i)));
  }
  const size = loadedTextSize(window);
  assert.ok(size <= MAX_LOADED_TEXT);
  assert.ok(size + pageTextSize > MAX_LOADED_TEXT);
  assert.equal(
    windowLines(window)[0]?.offset,
    (loads - pagesInBudget + 1) * linesPerPage,
  );
  assert.equal(
    windowLines(window).at(-1)?.offset,
    (loads + 1) * linesPerPage - 1,
  );
});

test("empty partial pages keep the window's text size", () => {
  let window = startWindow(backwardPage(longPage(1)));
  const empty = page({ start: 5, end: 5, size: 1_000_000, partial: true });
  window = prependPage(window, backwardPage(empty));
  window = appendPage(window, forwardPage(empty));
  assert.deepEqual(
    window.pages.map((entry) => entry.textSize),
    [pageTextSize],
  );
});

test("a single page over the text budget is kept", () => {
  const lines = Array.from(
    { length: Math.ceil(MAX_LOADED_TEXT / longText.length) + 1 },
    (_, offset) => ({ offset, text: longText, cutFrom: 0 }),
  );
  const oversized = page({ lines, end: lines.length, size: 1_000_000 });
  const older = prependPage(
    startWindow(backwardPage(longPage(0))),
    backwardPage(oversized),
  );
  const newer = appendPage(
    startWindow(forwardPage(longPage(0))),
    forwardPage(oversized),
  );
  assert.equal(windowLines(older).length, lines.length);
  assert.equal(windowLines(newer).length, lines.length);
});

test("empty partial pages only move the older cursor", () => {
  let window = startWindow(
    backwardPage(
      page({
        lines: [{ offset: 500, text: "row", cutFrom: 0 }],
        start: 500,
        end: 520,
        scannedTo: 500,
        size: 2000,
      }),
    ),
  );
  for (let i = 1; i <= 40; i += 1) {
    window = prependPage(
      window,
      backwardPage(
        page({
          start: 500 - i * 10,
          end: 510 - i * 10,
          scannedTo: 500 - i * 10,
          size: 2000,
          partial: true,
        }),
      ),
    );
  }
  assert.equal(window.pages.length, 1);
  assert.equal(olderCursor(window), 100);
  assert.equal(newerCursor(window), 520);
  assert.deepEqual(
    windowLines(window).map((row) => row.text),
    ["row"],
  );
});

test("empty partial pages only move the newer cursor", () => {
  let window = startWindow(
    forwardPage(
      page({
        lines: [{ offset: 0, text: "row", cutFrom: 0 }],
        start: 0,
        end: 20,
        scannedTo: 20,
        size: 2000,
      }),
    ),
  );
  for (let i = 1; i <= 20; i += 1) {
    window = appendPage(
      window,
      forwardPage(
        page({
          start: 10 * i,
          end: 10 * i + 10,
          scannedTo: 10 * i + 10,
          size: 2000,
          partial: true,
        }),
      ),
    );
  }
  assert.equal(window.pages.length, 1);
  assert.equal(newerCursor(window), 210);
  assert.equal(olderCursor(window), null);
  assert.deepEqual(
    windowLines(window).map((row) => row.text),
    ["row"],
  );
});

test("window lines flatten pages in file order", () => {
  const first = backwardPage(
    page({
      lines: [{ offset: 0, text: "a", cutFrom: 0 }],
      start: 0,
      end: 10,
      size: 30,
    }),
  );
  const second = forwardPage(
    page({
      lines: [{ offset: 10, text: "b", cutFrom: 0 }],
      start: 10,
      end: 20,
      size: 30,
    }),
  );
  const window = appendPage(startWindow(first), second);
  assert.deepEqual(
    windowLines(window).map((row) => row.text),
    ["a", "b"],
  );
});

test("describe JSON log line with nested message", () => {
  const row = describeLogLine(
    JSON.stringify({
      timestamp: "2026-01-02T03:04:05Z",
      level: "WARN",
      target: "cadmus::app",
      fields: { message: "battery low" },
    }),
  );
  assert.ok(row);
  assert.equal(row.level, "WARN");
  assert.equal(row.target, "cadmus::app");
  assert.equal(row.message, "battery low");
});

test("describe JSON log line with top-level message", () => {
  const row = describeLogLine(JSON.stringify({ message: "hello" }));
  assert.equal(row?.message, "hello");
  assert.equal(row?.level, "");
  assert.deepEqual(row?.fields, []);
});

test("describe JSON log line keeps every field's shown value", () => {
  const text =
    '{"timestamp":"2026-01-02T03:04:05Z","level":"INFO","target":"a::b","fields":{"message":"hi","text":"hello","count":3,"ratio":1.0,"big":12345678901234567890,"flag":true,"nested":{"a":1.0},"dotted.key":"v"}}';
  const row = describeLogLine(text);
  assert.ok(row);
  assert.equal(row.message, "hi");
  assert.deepEqual(row.fields, [
    { key: "text", value: "hello" },
    { key: "count", value: "3" },
    { key: "ratio", value: "1.0" },
    { key: "big", value: "12345678901234567890" },
    { key: "flag", value: "true" },
    { key: "nested", value: '{"a":1.0}' },
    { key: "dotted.key", value: "v" },
  ]);
  assert.match(prettyLogLine(text), /"ratio": 1\.0/);
  assert.match(prettyLogLine(text), /"big": 12345678901234567890/);
});

test("describe JSON log line without fields has none", () => {
  const row = describeLogLine(JSON.stringify({ level: "INFO" }));
  assert.deepEqual(row?.fields, []);
});

test("describe JSON log line ignores fields that are not an object", () => {
  assert.deepEqual(describeLogLine('{"fields":"nope"}')?.fields, []);
  assert.deepEqual(describeLogLine('{"fields":["a"]}')?.fields, []);
});

test("non-JSON and non-object lines are plain text", () => {
  assert.equal(describeLogLine("INFO plain text"), null);
  assert.equal(describeLogLine("[1,2,3]"), null);
  assert.equal(describeLogLine("42"), null);
});

test("shortTarget keeps the last two target parts", () => {
  assert.equal(shortTarget("a::b::c"), "b::c");
  assert.equal(shortTarget("a::b"), "a::b");
  assert.equal(shortTarget("a"), "a");
});

test("formatSnapshotTime pads hours, minutes and seconds", () => {
  assert.equal(formatSnapshotTime(new Date(2026, 10, 25, 4, 5, 9)), "04:05:09");
  assert.equal(
    formatSnapshotTime(new Date(2026, 10, 25, 23, 59, 0)),
    "23:59:00",
  );
});

test("formatLogDatetime and formatLogTime show local time", () => {
  const date = new Date(2026, 10, 25, 4, 5, 9);
  const pad = (value: number) => String(value).padStart(2, "0");
  const time = `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(
    date.getSeconds(),
  )}`;
  const timestamp = date.toISOString();
  assert.equal(formatLogTime(timestamp), time);
  assert.equal(
    formatLogDatetime(timestamp),
    `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(
      date.getDate(),
    )} ${time}`,
  );
});

test("log time formatters return an invalid timestamp unchanged", () => {
  assert.equal(formatLogDatetime("not a date"), "not a date");
  assert.equal(formatLogTime("not a date"), "not a date");
});

test("fieldValues counts values per field and skips plain text", () => {
  const lines = [
    {
      offset: 0,
      text: JSON.stringify({ fields: { path: "/a", value: 0 } }),
      cutFrom: 0,
    },
    {
      offset: 1,
      text: JSON.stringify({ fields: { path: "/a", value: 1 } }),
      cutFrom: 0,
    },
    {
      offset: 2,
      text: JSON.stringify({ fields: { path: "/b" } }),
      cutFrom: 0,
    },
    { offset: 3, text: "plain text", cutFrom: 0 },
  ];
  const values = fieldValues(lines);
  assert.equal(values.get("path")?.get("/a"), 2);
  assert.equal(values.get("path")?.get("/b"), 1);
  assert.equal(values.get("value")?.get("0"), 1);
  assert.equal(values.get("value")?.get("1"), 1);
  assert.equal(values.has("message"), false);
});

test("columnChars fits the key and values up to the maximum", () => {
  assert.equal(MAX_COLUMN_CHARS, 36);
  assert.equal(columnChars("path", ["/a"]), 7);
  assert.equal(columnChars("path", ["/very/long/path"]), 17);
  assert.equal(columnChars("path", ["x".repeat(100)]), MAX_COLUMN_CHARS);
  assert.equal(columnChars("k".repeat(80), []), MAX_COLUMN_CHARS);
});

test("formatBytes uses binary units", () => {
  assert.equal(formatBytes(512), "512 B");
  assert.equal(formatBytes(2048), "2.0 KB");
  assert.equal(formatBytes(20 * 1024 * 1024), "20 MB");
});

test("targetTree lists a target above its children in path order", () => {
  const nodes = targetTree([
    { target: "cadmus_core::device::rtc", lines: 5 },
    { target: "cadmus_core::device::wifi", lines: 3 },
    { target: "cadmus_core::lease", lines: 7 },
  ]);
  assert.deepEqual(
    nodes.map((node) => node.value),
    [
      "cadmus_core",
      "cadmus_core::device",
      "cadmus_core::device::rtc",
      "cadmus_core::device::wifi",
      "cadmus_core::lease",
    ],
  );
});

test("targetTree gives a prefix the lines of everything under it", () => {
  const nodes = targetTree([
    { target: "cadmus_core::library::importer", lines: 40 },
    { target: "cadmus_core::library::db", lines: 10 },
    { target: "cadmus_core::device::rtc", lines: 5 },
    { target: "cadmus_core::device::wifi", lines: 2 },
    { target: "cadmus::app", lines: 25 },
  ]);
  const byValue = new Map(nodes.map((node) => [node.value, node.lines]));
  assert.equal(byValue.get("cadmus_core"), 57);
  assert.equal(byValue.get("cadmus_core::library"), 50);
  assert.equal(byValue.get("cadmus_core::device"), 7);
  assert.equal(byValue.get("cadmus_core::device::rtc"), 5);
});

test("targetTree collapses a prefix whose only child carries its count", () => {
  const nodes = targetTree([
    { target: "cadmus::app", lines: 4 },
    { target: "cadmus_core", lines: 2 },
  ]);
  assert.deepEqual(
    nodes.map((node) => node.value),
    ["cadmus::app", "cadmus_core"],
  );
});

test("targetTree keeps a prefix that has lines of its own", () => {
  const nodes = targetTree([
    { target: "cadmus_core", lines: 2 },
    { target: "cadmus_core::db", lines: 3 },
  ]);
  assert.deepEqual(
    nodes.map((node) => [node.value, node.lines]),
    [
      ["cadmus_core", 5],
      ["cadmus_core::db", 3],
    ],
  );
});

test("targetTree sorts a target directly above its sub-targets", () => {
  const nodes = targetTree([
    { target: "a1", lines: 1 },
    { target: "a::b", lines: 2 },
    { target: "a", lines: 3 },
  ]);
  assert.deepEqual(
    nodes.map((node) => node.value),
    ["a", "a::b", "a1"],
  );
});

test("targetTree counts a target's own lines and its :: sub-targets only", () => {
  const nodes = targetTree([
    { target: "a::b", lines: 5 },
    { target: "a::bc", lines: 7 },
    { target: "a", lines: 1 },
  ]);
  const byValue = new Map(nodes.map((node) => [node.value, node.lines]));
  assert.equal(byValue.get("a"), 13);
  assert.equal(byValue.get("a::b"), 5);
  assert.equal(byValue.get("a::bc"), 7);
  assert.equal(byValue.has("a::b::c"), false);
});

test("copyText reports failure without a document to select from", async () => {
  assert.equal(await copyText("payload"), false);
});

test("offsetRange spans the loaded lines between both ends", () => {
  const lines = [
    { offset: 10 },
    { offset: 40 },
    { offset: 90 },
    { offset: 100 },
  ];
  assert.deepEqual(offsetRange(lines, 10, 90), [10, 40, 90]);
  assert.deepEqual(offsetRange(lines, 90, 10), [10, 40, 90]);
  assert.deepEqual(offsetRange(lines, 40, 40), [40]);
  assert.deepEqual(offsetRange(lines, 10, 100), [10, 40, 90, 100]);
});

test("offsetRange yields nothing for a line outside the window", () => {
  const lines = [{ offset: 10 }, { offset: 40 }];
  assert.deepEqual(offsetRange(lines, 10, 77), []);
  assert.deepEqual(offsetRange(lines, 77, 40), []);
});

test("numbers keep their text in browsers without JSON.rawJSON", () => {
  const json = JSON as unknown as { rawJSON?: unknown };
  const rawJson = json.rawJSON;
  json.rawJSON = undefined;
  try {
    const row = describeLogLine(
      '{"level":"INFO","fields":{"message":"\\"ratio\\":9","nested":{"ratio":2},"ratio":1.0,"id":12345678901234567890},"target":"a"}',
    );
    assert.deepEqual(row?.fields, [
      { key: "nested", value: '{"ratio":2}' },
      { key: "ratio", value: "1.0" },
      { key: "id", value: "12345678901234567890" },
    ]);
  } finally {
    json.rawJSON = rawJson;
  }
});
