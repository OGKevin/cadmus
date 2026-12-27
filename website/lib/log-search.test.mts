import assert from "node:assert/strict";
import { test } from "node:test";

import type { LogSeverity } from "./companion.ts";
import { targetTree } from "./companion-logs.ts";
import {
  MAX_VALUE_SUGGESTIONS,
  loadedNames,
  matchedField,
  suggest,
  type SearchNames,
  type Suggestion,
} from "./log-search.ts";

function names(overrides: Partial<SearchNames> = {}): SearchNames {
  return {
    levels: [],
    targets: [],
    fields: [],
    values: new Map(),
    ...overrides,
  };
}

function ids(list: Suggestion[]): string[] {
  return list.map((entry) => entry.id);
}

test("loaded lines alone give levels, targets, fields and values", () => {
  const texts = [
    '{"level":"WARN","fields":{"message":"a","path":"/x"},"target":"a::b"}',
    '{"level":"WARN","fields":{"message":"b","path":"/y"},"target":"a::c"}',
    "plain text",
  ];
  const loaded = loadedNames(
    texts.map((text, offset) => ({ offset, text, cutFrom: 0 })),
  );
  assert.deepEqual(
    loaded.levels.filter((entry) => entry.lines > 0),
    [{ level: "warn", lines: 2 }],
  );
  assert.deepEqual(loaded.targets, [
    { value: "a", lines: 2 },
    { value: "a::b", lines: 1 },
    { value: "a::c", lines: 1 },
  ]);
  assert.deepEqual(loaded.fields, [{ key: "path", lines: 2 }]);
  assert.deepEqual(suggest("path=/x", loaded)[0]?.action, {
    kind: "field",
    filter: { key: "path", match: "is", value: "/x" },
  });
});

test("target= is never offered as a Log field", () => {
  assert.deepEqual(ids(suggest("target=cadmus", loadedNames([]))), ["text"]);
});

test("empty input lists all completions and no text search", () => {
  const result = suggest(
    "",
    names({
      levels: [
        { level: "info", lines: 3 },
        { level: "error", lines: 2 },
      ],
      targets: targetTree([{ target: "cadmus", lines: 5 }]),
      fields: [
        { key: "zeta", lines: 4 },
        { key: "alpha", lines: 1 },
        { key: "level", lines: 4 },
        { key: "target", lines: 4 },
      ],
    }),
  );
  assert.equal(
    result.some((entry) => entry.action.kind === "text"),
    false,
  );
  assert.deepEqual(
    result.map((entry) => entry.action),
    [
      { kind: "complete", input: "level=" },
      { kind: "complete", input: "target=" },
      { kind: "complete", input: "alpha=" },
      { kind: "complete", input: "zeta=" },
    ],
  );
  assert.deepEqual(
    result.map((entry) => entry.lines),
    [5, 5, 1, 4],
  );
});

test("no equals keeps text first and completes matching names case-insensitively", () => {
  const result = suggest(
    "ERR",
    names({
      levels: [{ level: "error", lines: 1 }],
      fields: [{ key: "error", lines: 1 }],
    }),
  );
  assert.deepEqual(result[0].action, { kind: "text", text: "ERR" });
  assert.deepEqual(result[1].action, { kind: "complete", input: "error=" });
  assert.equal(result[1].lines, 1);
});

test("wifi keeps text first even when a field name contains it", () => {
  const result = suggest(
    "wifi",
    names({ fields: [{ key: "wifi_mode", lines: 2 }] }),
  );
  assert.deepEqual(result[0].action, { kind: "text", text: "wifi" });
  assert.deepEqual(result[1].action, { kind: "complete", input: "wifi_mode=" });
});

test("leading minus keeps the sign and drops level completions", () => {
  const result = suggest(
    "-err",
    names({
      levels: [{ level: "error", lines: 1 }],
      fields: [{ key: "error", lines: 1 }],
    }),
  );
  assert.deepEqual(result[0].action, { kind: "text", text: "-err" });
  assert.deepEqual(
    result.slice(1).map((entry) => entry.action),
    [{ kind: "complete", input: "-error=" }],
  );
});

test("level and target are offered only with names and take the level sum", () => {
  const withLevels = suggest(
    "",
    names({
      levels: [
        { level: "info", lines: 2 },
        { level: "warn", lines: 3 },
      ],
      targets: [{ value: "a", lines: 99 }],
    }),
  );
  assert.deepEqual(
    withLevels.map((entry) => entry.lines),
    [5, 5],
  );
  const withoutLevels = suggest(
    "",
    names({ targets: [{ value: "a", lines: 4 }] }),
  );
  assert.deepEqual(
    withoutLevels.map((entry) => entry.lines),
    [null],
  );
  const emptyLevels = suggest("", names());
  assert.deepEqual(emptyLevels, []);
});

test("known field values sort by lines then value and cap at the limit", () => {
  const values = new Map<string, number>();
  for (let index = 0; index < 12; index += 1) {
    values.set(`v${String(index).padStart(2, "0")}`, index);
  }
  values.set("same-a", 20);
  values.set("same-b", 20);
  const result = suggest(
    "path=",
    names({
      fields: [{ key: "path", lines: 100 }],
      values: new Map([["path", values]]),
    }),
  );
  const valueEntries = result.filter(
    (entry) =>
      entry.action.kind === "field" && entry.action.filter.match === "is",
  );
  assert.equal(valueEntries.length, MAX_VALUE_SUGGESTIONS);
  const first = result[0].action;
  assert.equal(first.kind, "field");
  if (first.kind === "field") assert.equal(first.filter.value, "same-a");
  const second = result[1].action;
  assert.equal(second.kind, "field");
  if (second.kind === "field") assert.equal(second.filter.value, "same-b");
  assert.equal(result.at(-1)?.id, "present");
});

test("exact typed value sorts to the front of known values", () => {
  const values = new Map([
    ["10", 50],
    ["100", 40],
    ["0", 1],
  ]);
  const result = suggest(
    "value=0",
    names({
      fields: [{ key: "value", lines: 91 }],
      values: new Map([["value", values]]),
    }),
  );
  assert.deepEqual(result[0].action, {
    kind: "field",
    filter: { key: "value", match: "is", value: "0" },
  });
  assert.deepEqual(result[0].lines, 1);
});

test("negated known value is isNot and target is hidden", () => {
  const fieldResult = suggest(
    "-mode=Off",
    names({
      fields: [{ key: "mode", lines: 1 }],
      values: new Map([["mode", new Map([["Off", 1]])]]),
    }),
  );
  assert.deepEqual(fieldResult[0].action, {
    kind: "field",
    filter: { key: "mode", match: "isNot", value: "Off" },
  });

  const targetResult = suggest(
    "-target=cadmus",
    names({
      targets: [{ value: "cadmus", lines: 2 }],
    }),
  );
  assert.deepEqual(targetResult[0].action, {
    kind: "target",
    target: "cadmus",
    hidden: true,
  });
});

test("typed value keeps spaces and further equals and is offered when unknown", () => {
  const result = suggest(
    "path=a=b c",
    names({
      fields: [{ key: "path", lines: 10 }],
      values: new Map([["path", new Map([["a", 5]])]]),
    }),
  );
  assert.equal(
    result.some((entry) => entry.id === "exact"),
    true,
  );
  const exact = result.find((entry) => entry.id === "exact");
  assert.deepEqual(exact?.action, {
    kind: "field",
    filter: { key: "path", match: "is", value: "a=b c" },
  });
  assert.equal(exact?.lines, null);
  assert.deepEqual(result.at(-1)?.action, { kind: "text", text: "path=a=b c" });
});

test("level values do not get an exact typed fallback", () => {
  const result = suggest(
    "level=critical",
    names({ levels: [{ level: "error", lines: 1 }] }),
  );
  assert.equal(
    result.some((entry) => entry.id === "exact"),
    false,
  );
  assert.deepEqual(result.at(-1)?.action, {
    kind: "text",
    text: "level=critical",
  });
});

test("empty value on a field offers present after its values", () => {
  const result = suggest(
    "path=",
    names({
      fields: [{ key: "path", lines: 7 }],
      values: new Map([["path", new Map([["/x", 7]])]]),
    }),
  );
  assert.deepEqual(result[0].action, {
    kind: "field",
    filter: { key: "path", match: "is", value: "/x" },
  });
  assert.deepEqual(result[1].action, {
    kind: "field",
    filter: { key: "path", match: "present", value: "" },
  });
  assert.equal(result[1].lines, 7);
  assert.equal(
    result.some((entry) => entry.action.kind === "text"),
    false,
  );

  const negated = suggest(
    "-path=",
    names({ fields: [{ key: "path", lines: 7 }] }),
  );
  assert.equal(
    negated.some((entry) => entry.id === "present"),
    false,
  );
});

test("-level only searches text", () => {
  const result = suggest(
    "-level=error",
    names({ levels: [{ level: "error", lines: 1 }] }),
  );
  assert.deepEqual(result, [
    { id: "text", action: { kind: "text", text: "-level=error" }, lines: null },
  ]);
});

test("unknown name puts text first and then the field filter", () => {
  const result = suggest(
    "a=b",
    names({
      levels: [{ level: "info", lines: 1 }],
      fields: [{ key: "path", lines: 1 }],
    }),
  );
  assert.deepEqual(result[0].action, { kind: "text", text: "a=b" });
  assert.deepEqual(result[1].action, {
    kind: "field",
    filter: { key: "a", match: "is", value: "b" },
  });
  assert.equal(result[1].lines, null);
});

test("unknown names need a name, value and Run names", () => {
  assert.deepEqual(
    suggest("a=", names({ levels: [{ level: "info", lines: 1 }] })).length,
    1,
  );
  assert.deepEqual(
    suggest("=b", names({ levels: [{ level: "info", lines: 1 }] })).length,
    1,
  );
  const launcher = suggest("a=b", names());
  assert.deepEqual(launcher, [
    { id: "text", action: { kind: "text", text: "a=b" }, lines: null },
  ]);
});

test("launcher log with empty names only returns text search", () => {
  assert.deepEqual(suggest("wifi", names()), [
    { id: "text", action: { kind: "text", text: "wifi" }, lines: null },
  ]);
  assert.deepEqual(suggest("", names()), []);
});

test("unknown name with minus is a hidden field filter", () => {
  const result = suggest(
    "-a=b",
    names({ levels: [{ level: "info", lines: 1 }] }),
  );
  assert.deepEqual(result[1].action, {
    kind: "field",
    filter: { key: "a", match: "isNot", value: "b" },
  });
});

test("a Log field key with a dot completes and filters", () => {
  const all = names({
    fields: [{ key: "log.target", lines: 2 }],
    values: new Map([["log.target", new Map([["x", 2]])]]),
  });
  assert.deepEqual(
    suggest("log.tar", all).map((entry) => entry.action),
    [
      { kind: "text", text: "log.tar" },
      { kind: "complete", input: "log.target=" },
    ],
  );
  const result = suggest("log.target=x", all);
  assert.deepEqual(result[0].action, {
    kind: "field",
    filter: { key: "log.target", match: "is", value: "x" },
  });
});

test("parent targets are suggested with added-up counts", () => {
  const targets = targetTree([
    { target: "cadmus_core::device::rtc", lines: 2 },
    { target: "cadmus_core::device::wifi", lines: 3 },
  ]);
  const parent = targets.find((node) => node.value === "cadmus_core::device");
  assert.equal(parent?.lines, 5);
  const result = suggest("target=device", names({ targets }));
  const suggestion = result.find(
    (entry) =>
      entry.action.kind === "target" &&
      entry.action.target === "cadmus_core::device",
  );
  assert.equal(suggestion?.lines, 5);
});

test("a typed parent with a single child is applied as typed", () => {
  const targets = targetTree([
    { target: "xml5ever::tokenizer", lines: 7 },
    { target: "cadmus", lines: 9 },
  ]);
  const [first] = suggest("-target=xml5ever", {
    levels: [{ level: "info", lines: 16 }],
    targets,
    fields: [],
    values: new Map(),
  });
  assert.deepEqual(first.action, {
    kind: "target",
    target: "xml5ever",
    hidden: true,
  });
  assert.equal(first.lines, 7);
});

test("known target value exact fallback carries hidden", () => {
  const result = suggest(
    "-target=unknown",
    names({ targets: [{ value: "known", lines: 1 }] }),
  );
  assert.deepEqual(result[0].action, {
    kind: "target",
    target: "unknown",
    hidden: true,
  });
  assert.equal(result[0].lines, null);
});

test("value contains is case-insensitive", () => {
  const result = suggest(
    "mode=AUTO",
    names({
      fields: [{ key: "mode", lines: 3 }],
      values: new Map([
        [
          "mode",
          new Map([
            ["Auto", 2],
            ["Off", 5],
          ]),
        ],
      ]),
    }),
  );
  const values = result.filter(
    (entry) =>
      entry.action.kind === "field" && entry.action.filter.match === "is",
  );
  assert.deepEqual(
    values.map((entry) =>
      entry.action.kind === "field" ? entry.action.filter.value : "",
    ),
    ["AUTO", "Auto"],
  );
});

test("suggestion ids are unique in every returned list", () => {
  const all = names({
    levels: [
      { level: "info", lines: 3 },
      { level: "error", lines: 1 },
    ],
    targets: targetTree([
      { target: "a", lines: 2 },
      { target: "a::b", lines: 1 },
    ]),
    fields: [
      { key: "path", lines: 4 },
      { key: "mode", lines: 2 },
    ],
    values: new Map([
      [
        "path",
        new Map([
          ["/x", 3],
          ["/y", 1],
        ]),
      ],
      [
        "mode",
        new Map([
          ["Auto", 1],
          ["Off", 1],
        ]),
      ],
    ]),
  });
  const inputs = [
    "",
    "a",
    "-p",
    "path=",
    "path=/",
    "path=/z",
    "mode=",
    "mode=A",
    "-mode=O",
    "level=",
    "level=e",
    "target=",
    "target=a",
    "-target=z",
    "a=b",
    "-level=x",
  ];
  for (const input of inputs) {
    const list = suggest(input, all);
    assert.equal(new Set(ids(list)).size, list.length, input);
  }
});

test("matchedField reports the field when only a field matches", () => {
  const fields = [
    { key: "module_name", value: "wlan_drv_gen4m" },
    { key: "other", value: "wlan" },
  ];
  assert.deepEqual(
    matchedField("Module already loaded", fields, "WLAN"),
    fields[0],
  );
  assert.equal(
    matchedField("Message contains wlan", fields, "wlan"),
    undefined,
  );
  assert.equal(matchedField("anything", fields, ""), undefined);
  assert.equal(matchedField("anything", fields, "   "), undefined);
  assert.equal(matchedField("anything", fields, "missing"), undefined);
});

test("completions put an exact name before a prefix and a prefix before the rest", () => {
  const actions = suggest("path", {
    levels: [{ level: "info", lines: 9 }],
    targets: [],
    fields: [
      { key: "db_path", lines: 5 },
      { key: "path", lines: 1 },
      { key: "path_kind", lines: 2 },
    ],
    values: new Map(),
  }).map((entry) => entry.action);
  assert.deepEqual(actions, [
    { kind: "text", text: "path" },
    { kind: "complete", input: "path=" },
    { kind: "complete", input: "path_kind=" },
    { kind: "complete", input: "db_path=" },
  ]);
});

test("a typed Log field value comes before values that only contain it", () => {
  const [first, second] = suggest("-mode=Off", {
    levels: [{ level: "info", lines: 9 }],
    targets: [],
    fields: [{ key: "mode", lines: 3 }],
    values: new Map([["mode", new Map([["PowerOff", 3]])]]),
  });
  assert.deepEqual(first.action, {
    kind: "field",
    filter: { key: "mode", match: "isNot", value: "Off" },
  });
  assert.equal(second.lines, 3);
});

test("!= hides like a leading minus", () => {
  const all = names({
    levels: [{ level: "error", lines: 1 }],
    targets: [{ value: "cadmus", lines: 2 }],
    fields: [{ key: "mode", lines: 1 }],
    values: new Map([["mode", new Map([["Off", 1]])]]),
  });
  for (const [bang, minus] of [
    ["mode!=Off", "-mode=Off"],
    ["mode!=", "-mode="],
    ["target!=cadmus", "-target=cadmus"],
  ]) {
    const [first] = suggest(bang, all);
    assert.deepEqual(first, suggest(minus, all)[0], bang);
  }
  assert.deepEqual(suggest("-mode!=Off", all)[0], suggest("mode!=Off", all)[0]);
  assert.deepEqual(
    suggest("level!=error", all).map((entry) => entry.action),
    [{ kind: "text", text: "level!=error" }],
  );
  assert.deepEqual(
    suggest("a!=b", all).map((entry) => entry.action),
    [
      { kind: "text", text: "a!=b" },
      { kind: "field", filter: { key: "a", match: "isNot", value: "b" } },
    ],
  );
});

test("only the first equals of a value with != in it separates", () => {
  const [first] = suggest(
    "path=a!=b",
    names({ fields: [{ key: "path", lines: 1 }] }),
  );
  assert.deepEqual(first.action, {
    kind: "field",
    filter: { key: "path", match: "is", value: "a!=b" },
  });
});

test("a name with ! completes to != and leaves out level", () => {
  const actions = suggest(
    "le!",
    names({
      levels: [{ level: "error", lines: 1 }],
      fields: [{ key: "lease", lines: 1 }],
    }),
  ).map((entry) => entry.action);
  assert.deepEqual(actions, [
    { kind: "text", text: "le!" },
    { kind: "complete", input: "lease!=" },
  ]);
});

test("a target namespace covers the target and everything below it", () => {
  const all = names({
    targets: targetTree([
      { target: "cadmus_core::device::rtc", lines: 2 },
      { target: "cadmus_core::device::wifi", lines: 3 },
      { target: "cadmus_core::db", lines: 9 },
    ]),
  });
  for (const [input, hidden] of [
    ["target=cadmus_core::device::*", false],
    ["target=cadmus_core::device::", false],
    ["target!=cadmus_core::device::*", true],
    ["-target=cadmus_core::device::*", true],
  ] as const) {
    const [first] = suggest(input, all);
    assert.deepEqual(
      first.action,
      { kind: "target", target: "cadmus_core::device", hidden },
      input,
    );
    assert.equal(first.lines, 5);
  }
});
