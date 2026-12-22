import assert from "node:assert/strict";
import test from "node:test";
import { loadDocsSearchIndex, searchIndexUrl } from "./load.ts";

test("loads one local file on first use, caches it and retries after failure", async () => {
  const originalFetch = globalThis.fetch;
  const calls: string[] = [];
  let fail = true;
  globalThis.fetch = (async (input: RequestInfo | URL) => {
    calls.push(String(input));
    if (fail) {
      fail = false;
      return new Response("offline", { status: 503 });
    }
    return new Response(
      JSON.stringify({ version: 1, pages: [{ id: "en:/en/guide/" }] }),
      { status: 200, headers: { "content-type": "application/json" } },
    );
  }) as typeof fetch;

  try {
    assert.equal(searchIndexUrl(), "/_shared/docs-search.json");
    await assert.rejects(loadDocsSearchIndex());
    const index = await loadDocsSearchIndex();
    await loadDocsSearchIndex();

    assert.equal(index.version, 1);
    assert.deepEqual(calls, [
      "/_shared/docs-search.json",
      "/_shared/docs-search.json",
    ]);
  } finally {
    globalThis.fetch = originalFetch;
  }
});
