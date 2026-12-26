import assert from "node:assert/strict";
import test from "node:test";
import {
  classifyPurchaseFailure,
  dictionaryPageUrl,
  livePurchasesApi,
  parsePurchases,
  paymentLink,
} from "./companion-reader-dict.ts";

test("dictionaryPageUrl puts the page locale in front of reader.dict paths", () => {
  const website = "https://www.reader-dict.com/get/es/fr";
  const paid = { source: "readerDictPaid", website } as const;
  assert.equal(
    dictionaryPageUrl(paid, "fr"),
    "https://www.reader-dict.com/fr/get/es/fr",
  );
  assert.equal(
    dictionaryPageUrl({ source: "readerDictMonolingual", website }, "it"),
    "https://www.reader-dict.com/it/get/es/fr",
  );
  assert.equal(dictionaryPageUrl(paid, "en"), website);
  assert.equal(
    dictionaryPageUrl({ source: "unspecified", website }, "fr"),
    website,
  );
  assert.equal(
    dictionaryPageUrl({ source: "readerDictPaid", website: "" }, "fr"),
    "",
  );
});

const checked = "2026-12-26T12:00:00Z";

function errorWith(code: string, status?: number): Error {
  return Object.assign(new Error("failed"), {
    code,
    ...(status === undefined ? {} : { status }),
  });
}

type FetchCall = { url: unknown; init: RequestInit };

async function withStubbedFetch(
  respond: (url: string, init: RequestInit) => Response | Promise<Response>,
  run: (calls: FetchCall[]) => Promise<void>,
): Promise<void> {
  const calls: FetchCall[] = [];
  const original = globalThis.fetch;
  globalThis.fetch = (async (input: unknown, init?: RequestInit) => {
    calls.push({ url: input, init: init ?? {} });
    return respond(String(input), init ?? {});
  }) as typeof fetch;
  try {
    await run(calls);
  } finally {
    globalThis.fetch = original;
  }
}

function jsonResponse(value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

function requestBody(call: FetchCall | undefined): unknown {
  assert.ok(call);
  assert.equal(typeof call.init.body, "string");
  return JSON.parse(String(call.init.body));
}

test("parsePurchases reads entries, pending codes and the restore request", () => {
  const parsed = parsePurchases({
    dictionaries: [
      {
        id: "paid:es-fr",
        status: "READER_DICT_PURCHASE_STATUS_ACTIVE",
        order: "01KDCX7Q2M",
        fromLanguage: "es",
        toLanguage: "fr",
        kind: "DICTIONARY_KIND_BILINGUAL",
      },
      {
        id: "paid:all-fr",
        status: "READER_DICT_PURCHASE_STATUS_REVOKED",
        order: "01KDCX7Q2M",
        fromLanguage: "",
        toLanguage: "fr",
        kind: "DICTIONARY_KIND_UNIVERSAL",
      },
      {
        id: "paid:de-en",
        status: "READER_DICT_PURCHASE_STATUS_NEEDS_RESTORE",
        order: "01KDCX7Q3N",
        fromLanguage: "de",
        toLanguage: "en",
        kind: "DICTIONARY_KIND_BILINGUAL",
      },
      {
        id: "paid:future",
        status: "READER_DICT_PURCHASE_STATUS_FUTURE",
        kind: "DICTIONARY_KIND_FUTURE",
      },
    ],
    pending: [
      {
        id: "paid:fr-en",
        code: "WDJB-MJHT",
        url: "https://www.reader-dict.com/device/WDJB-MJHT",
        expires: checked,
        fromLanguage: "fr",
        toLanguage: "en",
        kind: "DICTIONARY_KIND_BILINGUAL",
      },
    ],
    restore: { code: "REST-CODE", expires: checked },
    licenseRejected: true,
  });
  assert.deepEqual(parsed.dictionaries, [
    {
      id: "paid:es-fr",
      status: "active",
      order: "01KDCX7Q2M",
      fromLanguage: "es",
      toLanguage: "fr",
      kind: "bilingual",
    },
    {
      id: "paid:all-fr",
      status: "revoked",
      order: "01KDCX7Q2M",
      fromLanguage: "",
      toLanguage: "fr",
      kind: "universal",
    },
    {
      id: "paid:de-en",
      status: "needsRestore",
      order: "01KDCX7Q3N",
      fromLanguage: "de",
      toLanguage: "en",
      kind: "bilingual",
    },
    {
      id: "paid:future",
      status: "unspecified",
      order: "",
      fromLanguage: "",
      toLanguage: "",
      kind: "unspecified",
    },
  ]);
  assert.deepEqual(parsed.pending, [
    {
      id: "paid:fr-en",
      code: "WDJB-MJHT",
      url: "https://www.reader-dict.com/device/WDJB-MJHT",
      expires: checked,
      fromLanguage: "fr",
      toLanguage: "en",
      kind: "bilingual",
    },
  ]);
  assert.deepEqual(parsed.restore, { code: "REST-CODE", expires: checked });
  assert.equal(parsed.licenseRejected, true);
});

test("parsePurchases tolerates missing fields and a missing restore", () => {
  assert.deepEqual(parsePurchases({}), {
    dictionaries: [],
    pending: [],
    restore: null,
    licenseRejected: false,
  });
  assert.deepEqual(parsePurchases({ restore: {}, licenseRejected: false }), {
    dictionaries: [],
    pending: [],
    restore: { code: "", expires: "" },
    licenseRejected: false,
  });
  assert.throws(() => parsePurchases({ dictionaries: {} }), /expected a list/);
});

test("purchase calls use the Companion procedures and their request bodies", async () => {
  await withStubbedFetch(
    () =>
      jsonResponse({
        dictionaries: [],
        pending: [],
        restore: { code: "REST-CODE", expires: checked },
        licenseRejected: false,
      }),
    async (calls) => {
      await livePurchasesApi.getPurchases("123456");
      await livePurchasesApi.startPurchase("123456", "paid:es-fr", "fr");
      const restored = await livePurchasesApi.startRestore("123456");
      const removed = await livePurchasesApi.removePurchase(
        "123456",
        "paid:de-en",
      );
      assert.deepEqual(
        calls.map((call) => call.url),
        [
          "/cadmus.api.public.v1.ReaderDict/GetPurchases",
          "/cadmus.api.public.v1.ReaderDict/StartPurchase",
          "/cadmus.api.public.v1.ReaderDict/StartRestore",
          "/cadmus.api.public.v1.ReaderDict/RemovePurchase",
        ],
      );
      assert.deepEqual(requestBody(calls[0]), {});
      assert.deepEqual(requestBody(calls[1]), {
        id: "paid:es-fr",
        locale: "fr",
      });
      assert.deepEqual(requestBody(calls[2]), {});
      assert.deepEqual(requestBody(calls[3]), { id: "paid:de-en" });
      assert.equal(calls[0]?.init.headers?.["Authorization"], "Bearer 123456");
      assert.equal(calls[3]?.init.headers?.["Authorization"], "Bearer 123456");
      assert.deepEqual(restored.restore, {
        code: "REST-CODE",
        expires: checked,
      });
      assert.deepEqual(removed.restore, {
        code: "REST-CODE",
        expires: checked,
      });
    },
  );
});

test("classifyPurchaseFailure maps Connect codes and network failures", () => {
  assert.equal(
    classifyPurchaseFailure(
      Object.assign(new Error("denied"), { status: 401 }),
    ),
    "unauthorized",
  );
  assert.equal(
    classifyPurchaseFailure(errorWith("unauthenticated")),
    "unauthorized",
  );
  assert.equal(
    classifyPurchaseFailure(errorWith("failed_precondition")),
    "noKey",
  );
  assert.equal(
    classifyPurchaseFailure(errorWith("unavailable")),
    "unreachable",
  );
  assert.equal(classifyPurchaseFailure(errorWith("internal")), "service");
  assert.equal(
    classifyPurchaseFailure(errorWith("resource_exhausted")),
    "tooMany",
  );
  assert.equal(
    classifyPurchaseFailure(errorWith("permission_denied")),
    "rejected",
  );
  assert.equal(classifyPurchaseFailure(errorWith("invalid_argument")), "other");
  assert.equal(classifyPurchaseFailure(errorWith("not_found")), "other");
  assert.equal(
    classifyPurchaseFailure(errorWith("unavailable", 503)),
    "unreachable",
  );
  assert.equal(
    classifyPurchaseFailure(new TypeError("Failed to fetch")),
    "connection",
  );
  assert.equal(
    classifyPurchaseFailure(new Error("unexpected response")),
    "other",
  );
});

test("paymentLink accepts HTTPS and development HTTP addresses only", () => {
  const https = "https://www.reader-dict.com/device/WDJB-MJHT";
  assert.equal(paymentLink(https), https);
  const local = "http://localhost:8080/device/WDJB-MJHT";
  assert.equal(paymentLink(local), local);
  const loopback = "http://127.0.0.1:8080/device/WDJB-MJHT";
  assert.equal(paymentLink(loopback), loopback);
  const lan = "http://192.168.1.20:8080/device/WDJB-MJHT";
  assert.equal(paymentLink(lan), lan);
  assert.equal(paymentLink("http://example.com/device/WDJB-MJHT"), null);
  assert.equal(paymentLink("javascript:alert(1)"), null);
  assert.equal(paymentLink("not a url"), null);
  assert.equal(paymentLink("ftp://example.com/device/WDJB-MJHT"), null);
});
