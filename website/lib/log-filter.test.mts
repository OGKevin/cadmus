import assert from "node:assert/strict";
import test from "node:test";
import type { LogFilter } from "./companion.ts";
import {
  appliedFilters,
  applyFilter,
  NO_FILTER,
  toggleLevel,
} from "./log-filter.ts";

function clone(filter: LogFilter): LogFilter {
  return {
    levels: [...filter.levels],
    targets: [...filter.targets],
    hiddenTargets: [...filter.hiddenTargets],
    fields: filter.fields.map((field) => ({ ...field })),
    text: filter.text,
  };
}

test("applyFilter trims and clears search text without mutating", () => {
  const initial = clone(NO_FILTER);
  const withText = applyFilter(NO_FILTER, { kind: "text", text: "  needle " });
  assert.equal(withText.text, "needle");
  assert.notEqual(withText, NO_FILTER);
  assert.deepEqual(NO_FILTER, initial);
  assert.equal(
    applyFilter(withText, { kind: "text", text: " needle " }),
    withText,
  );
  const cleared = applyFilter(withText, { kind: "text", text: "   " });
  assert.equal(cleared.text, "");
  assert.notEqual(cleared, withText);
  assert.equal(withText.text, "needle");
});

test("applyFilter adds each level once in level order", () => {
  let filter = applyFilter(NO_FILTER, { kind: "level", level: "warn" });
  filter = applyFilter(filter, { kind: "level", level: "error" });
  assert.deepEqual(filter.levels, ["warn", "error"]);
  assert.equal(applyFilter(filter, { kind: "level", level: "warn" }), filter);
  filter = applyFilter(filter, { kind: "level", level: "debug" });
  assert.deepEqual(filter.levels, ["debug", "warn", "error"]);
});

test("toggleLevel removes a level and orders the rest by level order", () => {
  let filter = toggleLevel(NO_FILTER, "error");
  filter = toggleLevel(filter, "info");
  filter = toggleLevel(filter, "trace");
  assert.deepEqual(filter.levels, ["trace", "info", "error"]);
  const removed = toggleLevel(filter, "info");
  assert.deepEqual(removed.levels, ["trace", "error"]);
  assert.deepEqual(filter.levels, ["trace", "info", "error"]);
});

test("applyFilter moves a target between targets and hidden targets", () => {
  const initial = clone(NO_FILTER);
  let filter = applyFilter(NO_FILTER, {
    kind: "target",
    target: "a::b",
    hidden: false,
  });
  assert.deepEqual(filter.targets, ["a::b"]);
  assert.deepEqual(filter.hiddenTargets, []);
  assert.equal(
    applyFilter(filter, { kind: "target", target: "a::b", hidden: false }),
    filter,
  );
  filter = applyFilter(filter, {
    kind: "target",
    target: "a::b",
    hidden: true,
  });
  assert.deepEqual(filter.targets, []);
  assert.deepEqual(filter.hiddenTargets, ["a::b"]);
  const hidden = filter;
  filter = applyFilter(filter, {
    kind: "target",
    target: "a::b",
    hidden: false,
  });
  assert.deepEqual(filter.targets, ["a::b"]);
  assert.deepEqual(filter.hiddenTargets, []);
  assert.deepEqual(hidden.hiddenTargets, ["a::b"]);
  assert.deepEqual(NO_FILTER, initial);
});

test("applyFilter adds unique fields and resolves contradictions", () => {
  const isPathA = { key: "path", match: "is" as const, value: "/a" };
  const isPathB = { key: "path", match: "is" as const, value: "/b" };
  const notPathA = { key: "path", match: "isNot" as const, value: "/a" };
  const notPathB = { key: "path", match: "isNot" as const, value: "/b" };
  const presentPath = { key: "path", match: "present" as const, value: "" };
  const isOtherA = { key: "other", match: "is" as const, value: "/a" };

  let filter = applyFilter(NO_FILTER, { kind: "field", filter: isPathA });
  assert.deepEqual(filter.fields, [isPathA]);
  assert.equal(
    applyFilter(filter, { kind: "field", filter: { ...isPathA } }),
    filter,
  );
  filter = applyFilter(filter, { kind: "field", filter: notPathA });
  assert.deepEqual(filter.fields, [notPathA]);
  assert.equal(
    applyFilter(filter, { kind: "field", filter: notPathA }),
    filter,
  );
  filter = applyFilter(filter, { kind: "field", filter: isPathA });
  assert.deepEqual(filter.fields, [isPathA]);

  for (const field of [isPathB, notPathA, notPathB, isOtherA]) {
    filter = applyFilter(filter, { kind: "field", filter: field });
  }
  assert.deepEqual(filter.fields, [notPathA, notPathB, isOtherA]);
  const beforePresent = clone(filter);
  const withPresent = applyFilter(filter, {
    kind: "field",
    filter: presentPath,
  });
  assert.deepEqual(withPresent.fields, [
    notPathA,
    notPathB,
    isOtherA,
    presentPath,
  ]);
  assert.deepEqual(filter, beforePresent);

  const withIs = applyFilter(withPresent, {
    kind: "field",
    filter: isPathB,
  });
  assert.deepEqual(withIs.fields, [notPathA, isOtherA, isPathB]);
  const replaced = applyFilter(withPresent, { kind: "field", filter: isPathA });
  assert.deepEqual(replaced.fields, [notPathB, isOtherA, isPathA]);
  assert.equal(
    applyFilter(withPresent, { kind: "field", filter: presentPath }),
    withPresent,
  );
});

test("appliedFilters lists entries in contract order with stable unique ids", () => {
  const filter: LogFilter = {
    levels: ["warn"],
    targets: ["cadmus", "target"],
    hiddenTargets: ["noise"],
    fields: [
      { key: "target", match: "is", value: "cadmus" },
      { key: "path", match: "isNot", value: "/x" },
    ],
    text: "needle",
  };
  const before = clone(filter);
  const applied = appliedFilters(filter);
  assert.deepEqual(
    applied.map((entry) => entry.action),
    [
      { kind: "text", text: "needle" },
      { kind: "target", target: "cadmus", hidden: false },
      { kind: "target", target: "target", hidden: false },
      { kind: "target", target: "noise", hidden: true },
      { kind: "field", filter: filter.fields[0] },
      { kind: "field", filter: filter.fields[1] },
    ],
  );
  assert.deepEqual(
    applied.map((entry) => entry.hides),
    [false, false, false, true, false, true],
  );
  const ids = applied.map((entry) => entry.id);
  assert.equal(new Set(ids).size, ids.length);
  assert.deepEqual(
    appliedFilters(filter).map((entry) => entry.id),
    ids,
  );
  assert.deepEqual(filter, before);

  const byId = new Map(applied.map((entry) => [entry.id, entry]));
  const text = byId.get("text");
  const target = byId.get(ids[1]);
  const hidden = byId.get(ids[3]);
  const fieldIs = byId.get(ids[4]);
  const fieldIsNot = byId.get(ids[5]);
  assert.ok(text && target && hidden && fieldIs && fieldIsNot);

  assert.deepEqual(text.rest, { ...filter, text: "" });
  assert.deepEqual(target.rest, {
    ...filter,
    targets: ["target"],
  });
  assert.deepEqual(hidden.rest, {
    ...filter,
    hiddenTargets: [],
  });
  assert.deepEqual(fieldIs.rest, {
    ...filter,
    fields: [{ key: "path", match: "isNot", value: "/x" }],
  });
  assert.deepEqual(fieldIsNot.rest, {
    ...filter,
    fields: [{ key: "target", match: "is", value: "cadmus" }],
  });
  assert.deepEqual(appliedFilters(NO_FILTER), []);
});
