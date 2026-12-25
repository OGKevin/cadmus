import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

function readSource(path: string): string {
  return readFileSync(new URL(path, import.meta.url), "utf8");
}

test("book text uses the default reader font of Cadmus", () => {
  const settings = readSource("../../../crates/core/src/settings/mod.rs");
  const family = /DEFAULT_FONT_FAMILY: &str = "([^"]+)"/.exec(settings)?.[1];
  assert.ok(family, "DEFAULT_FONT_FAMILY not found in the Cadmus settings");

  const reader = readSource("./fonts.ts").split("export const reader")[1] ?? "";
  assert.ok(
    reader.includes(`"./fonts/${family}-Regular.woff2"`),
    `Cadmus now defaults to "${family}"; update the demo font as described in AGENTS.md`,
  );
});
