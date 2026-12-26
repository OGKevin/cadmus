import assert from "node:assert/strict";
import test from "node:test";
import {
  cancelInstall,
  classifyCompanionFailure,
  deleteDictionary,
  getDictionariesOverview,
  getInstallOptions,
  installDictionary,
  listAvailableDictionaries,
  parseAvailableDictionaries,
  parseAvailableDictionary,
  parseDictionariesOverview,
  parseDictionaryInstall,
  parseIndexProgress,
  parseInstallOptions,
  parseInstalledDictionary,
  parseSourceStatus,
  refreshDictionaries,
  type AvailableDictionary,
  type InstalledDictionary,
} from "./companion.ts";
import {
  availableName,
  availableSearchText,
  dictionaryName,
  filterAvailable,
  formatAge,
  formatBytes,
  formatCount,
  formatDataVersion,
  formatDate,
  formatPrice,
  formatTime,
  fromOptions,
  installedName,
  isPaid,
  languageLabel,
  sortAvailable,
  sourceOptions,
  toOptions,
} from "./companion-dictionaries.ts";

const checked = "2026-12-22T08:30:00Z";

function entry(
  overrides: Partial<AvailableDictionary> = {},
): AvailableDictionary {
  return {
    id: "reader-fr",
    source: "readerDictMonolingual",
    fromLanguage: "fr",
    toLanguage: "fr",
    headwords: 142_000,
    version: "2025.01",
    released: "2025-01-15T00:00:00Z",
    offersEtymologies: true,
    website: "https://www.reader-dict.com/",
    licence: "CC BY-SA 4.0",
    kind: "monolingual",
    ...overrides,
  };
}

test("parseIndexProgress reads uint64 strings and proto3 defaults", () => {
  assert.deepEqual(parseIndexProgress({ indexed: "1200", total: "2400" }), {
    indexed: 1200,
    total: 2400,
  });
  assert.deepEqual(parseIndexProgress({}), { indexed: 0, total: 0 });
  assert.throws(
    () => parseIndexProgress({ indexed: -1 }),
    /expected an unsigned integer/,
  );
  assert.throws(
    () => parseIndexProgress({ total: "many" }),
    /expected an unsigned integer/,
  );
  assert.throws(() => parseIndexProgress([]), /is not an object/);
});

test("parseInstalledDictionary reads every field and tolerates unknown enums", () => {
  const parsed = parseInstalledDictionary({
    id: "reader-fr",
    source: "DICTIONARY_SOURCE_READER_DICT_MONOLINGUAL",
    label: "French",
    fromLanguage: "fr",
    toLanguage: "fr",
    version: "2024.09",
    availableVersion: "2025.01",
    fileDate: "2026-09-14T00:00:00Z",
    availableFileDate: "2026-12-09T00:00:00Z",
    updateAvailable: true,
    sizeBytes: "88234567",
    etymologies: true,
    indexing: { indexed: "100", total: "100" },
    kind: "DICTIONARY_KIND_MONOLINGUAL",
  });
  assert.deepEqual(parsed, {
    id: "reader-fr",
    source: "readerDictMonolingual",
    label: "French",
    fromLanguage: "fr",
    toLanguage: "fr",
    version: "2024.09",
    availableVersion: "2025.01",
    fileDate: "2026-09-14T00:00:00Z",
    availableFileDate: "2026-12-09T00:00:00Z",
    updateAvailable: true,
    sizeBytes: 88_234_567,
    etymologies: true,
    indexing: { indexed: 100, total: 100 },
    kind: "monolingual",
  });

  const bare = parseInstalledDictionary({});
  assert.deepEqual(bare, {
    id: "",
    source: "unspecified",
    label: "",
    fromLanguage: "",
    toLanguage: "",
    version: "",
    availableVersion: "",
    fileDate: "",
    availableFileDate: "",
    updateAvailable: false,
    sizeBytes: 0,
    etymologies: false,
    indexing: null,
    kind: "unspecified",
  });
  assert.equal(
    parseInstalledDictionary({ source: "DICTIONARY_SOURCE_NEW" }).source,
    "unspecified",
  );
  assert.equal(
    parseInstalledDictionary({ source: "DICTIONARY_SOURCE_MANUAL" }).source,
    "manual",
  );
  assert.equal(
    parseInstalledDictionary({ kind: "DICTIONARY_KIND_NEW" }).kind,
    "unspecified",
  );
  assert.throws(
    () => parseInstalledDictionary({ label: 7 }),
    /expected a string/,
  );
  assert.throws(
    () => parseInstalledDictionary({ indexing: "running" }),
    /expected an object/,
  );
  assert.throws(
    () => parseInstalledDictionary({ source: 2 }),
    /expected an enum name/,
  );
});

test("parseDictionaryInstall maps phases, failures and omitted defaults", () => {
  const parsed = parseDictionaryInstall({
    id: "reader-it",
    phase: "INSTALL_PHASE_DOWNLOADING",
    etymologies: false,
    downloadedBytes: "1800000",
    totalBytes: "3900000",
  });
  assert.deepEqual(parsed, {
    id: "reader-it",
    phase: "downloading",
    etymologies: false,
    downloadedBytes: 1_800_000,
    totalBytes: 3_900_000,
    failure: "unspecified",
  });
  assert.deepEqual(parseDictionaryInstall({}), {
    id: "",
    phase: "unspecified",
    etymologies: false,
    downloadedBytes: 0,
    totalBytes: 0,
    failure: "unspecified",
  });
  assert.equal(
    parseDictionaryInstall({
      phase: "INSTALL_PHASE_FAILED",
      failure: "INSTALL_FAILURE_INSUFFICIENT_SPACE",
    }).failure,
    "insufficientSpace",
  );
  assert.equal(
    parseDictionaryInstall({
      phase: "INSTALL_PHASE_FAILED",
      failure: "INSTALL_FAILURE_LICENSE_REJECTED",
    }).failure,
    "licenseRejected",
  );
  assert.equal(
    parseDictionaryInstall({ phase: "INSTALL_PHASE_QUEUED" }).phase,
    "queued",
  );
  assert.equal(
    parseDictionaryInstall({ phase: "INSTALL_PHASE_SOMETHING" }).phase,
    "unspecified",
  );
  assert.equal(
    parseDictionaryInstall({ failure: "INSTALL_FAILURE_SOMETHING" }).failure,
    "unspecified",
  );
  assert.throws(
    () => parseDictionaryInstall({ downloadedBytes: "1.5" }),
    /expected an unsigned integer/,
  );
});

test("parseSourceStatus reads timestamps and unknown sources", () => {
  assert.deepEqual(
    parseSourceStatus({
      source: "DICTIONARY_SOURCE_READER_DICT_MONOLINGUAL",
      checked,
      failed: true,
    }),
    { source: "readerDictMonolingual", checked, failed: true },
  );
  assert.deepEqual(parseSourceStatus({}), {
    source: "unspecified",
    checked: "",
    failed: false,
  });
  assert.equal(
    parseSourceStatus({ source: "DICTIONARY_SOURCE_FUTURE" }).source,
    "unspecified",
  );
  assert.equal(
    parseSourceStatus({ source: "DICTIONARY_SOURCE_READER_DICT_PAID" }).source,
    "readerDictPaid",
  );
  assert.throws(() => parseSourceStatus({ checked: 12 }), /expected a string/);
});

test("parseDictionariesOverview nests every message and defaults", () => {
  const parsed = parseDictionariesOverview({
    installed: [
      {
        id: "manual-spanish",
        source: "DICTIONARY_SOURCE_MANUAL",
        label: "Spanish",
        sizeBytes: "19600000",
      },
    ],
    installs: [
      {
        id: "reader-fr",
        phase: "INSTALL_PHASE_UNPACKING",
        etymologies: true,
      },
    ],
    sources: [
      {
        source: "DICTIONARY_SOURCE_READER_DICT_MONOLINGUAL",
        checked,
        failed: false,
      },
    ],
  });
  assert.equal(parsed.installed[0]?.source, "manual");
  assert.equal(parsed.installed[0]?.sizeBytes, 19_600_000);
  assert.equal(parsed.installed[0]?.indexing, null);
  assert.equal(parsed.installs[0]?.phase, "unpacking");
  assert.equal(parsed.sources[0]?.checked, checked);
  assert.deepEqual(parseDictionariesOverview({}), {
    installed: [],
    installs: [],
    sources: [],
  });
  assert.throws(
    () => parseDictionariesOverview({ installed: {} }),
    /expected a list/,
  );
  assert.throws(
    () => parseDictionariesOverview({ installs: [null] }),
    /is not an object/,
  );
});

test("parseAvailableDictionary and parseAvailableDictionaries read full entries", () => {
  const parsed = parseAvailableDictionaries({
    dictionaries: [
      {
        id: "reader-de",
        source: "DICTIONARY_SOURCE_READER_DICT_MONOLINGUAL",
        fromLanguage: "de",
        toLanguage: "de",
        headwords: "184000",
        version: "2025.02",
        released: "2025-02-03T00:00:00Z",
        offersEtymologies: false,
        website: "https://www.reader-dict.com/",
        licence: "CC BY-SA 4.0",
        kind: "DICTIONARY_KIND_MONOLINGUAL",
      },
    ],
  });
  assert.deepEqual(parsed.dictionaries[0], {
    id: "reader-de",
    source: "readerDictMonolingual",
    fromLanguage: "de",
    toLanguage: "de",
    headwords: 184_000,
    version: "2025.02",
    released: "2025-02-03T00:00:00Z",
    offersEtymologies: false,
    website: "https://www.reader-dict.com/",
    licence: "CC BY-SA 4.0",
    kind: "monolingual",
  });
  assert.deepEqual(parseAvailableDictionary({}), {
    id: "",
    source: "unspecified",
    fromLanguage: "",
    toLanguage: "",
    headwords: 0,
    version: "",
    released: "",
    offersEtymologies: false,
    website: "",
    licence: "",
    kind: "unspecified",
  });
  assert.deepEqual(parseAvailableDictionaries({}), { dictionaries: [] });
  assert.equal(
    parseAvailableDictionary({ source: "DICTIONARY_SOURCE_OTHER" }).source,
    "unspecified",
  );
  assert.equal(
    parseAvailableDictionary({ kind: "DICTIONARY_KIND_OTHER" }).kind,
    "unspecified",
  );

  const paid = parseAvailableDictionaries({
    dictionaries: [
      {
        id: "reader-dict-paid:es-fr",
        source: "DICTIONARY_SOURCE_READER_DICT_PAID",
        fromLanguage: "es",
        toLanguage: "fr",
        kind: "DICTIONARY_KIND_BILINGUAL",
        price: { cents: 499, currency: "EUR" },
      },
      {
        id: "reader-dict-paid:all-fr",
        source: "DICTIONARY_SOURCE_READER_DICT_PAID",
        fromLanguage: "",
        toLanguage: "fr",
        kind: "DICTIONARY_KIND_UNIVERSAL",
      },
      {
        id: "reader-dict-paid:unknown",
        source: "DICTIONARY_SOURCE_READER_DICT_PAID",
        fromLanguage: "de",
        toLanguage: "fr",
        kind: "DICTIONARY_KIND_UNKNOWN",
      },
      {
        id: "reader-fr",
        source: "DICTIONARY_SOURCE_READER_DICT_MONOLINGUAL",
        fromLanguage: "fr",
        toLanguage: "fr",
        kind: "DICTIONARY_KIND_MONOLINGUAL",
      },
    ],
  }).dictionaries;
  assert.deepEqual(paid[0], {
    ...entry({
      id: "reader-dict-paid:es-fr",
      source: "readerDictPaid",
      fromLanguage: "es",
      toLanguage: "fr",
      kind: "bilingual",
      price: { cents: 499, currency: "EUR" },
    }),
    headwords: 0,
    version: "",
    released: "",
    offersEtymologies: false,
    website: "",
    licence: "",
  });
  assert.deepEqual(paid[1], {
    ...entry({
      id: "reader-dict-paid:all-fr",
      source: "readerDictPaid",
      fromLanguage: "",
      toLanguage: "fr",
      kind: "universal",
    }),
    headwords: 0,
    version: "",
    released: "",
    offersEtymologies: false,
    website: "",
    licence: "",
  });
  assert.equal(paid[1]?.price, undefined);
  assert.equal(paid[2]?.kind, "unspecified");
  assert.equal(paid[2]?.price, undefined);
  assert.equal(paid[3]?.source, "readerDictMonolingual");
  assert.equal(paid[3]?.price, undefined);
  assert.throws(
    () => parseAvailableDictionary({ headwords: -5 }),
    /expected an unsigned integer/,
  );
  assert.throws(
    () => parseAvailableDictionaries({ dictionaries: [3] }),
    /is not an object/,
  );
});

test("parseInstallOptions reads sizes and omitted defaults", () => {
  assert.deepEqual(
    parseInstallOptions({
      options: [
        { etymologies: false, downloadBytes: "33112000" },
        { etymologies: true, downloadBytes: "42000000" },
      ],
    }),
    {
      options: [
        { etymologies: false, downloadBytes: 33_112_000 },
        { etymologies: true, downloadBytes: 42_000_000 },
      ],
    },
  );
  assert.deepEqual(parseInstallOptions({}), { options: [] });
  assert.deepEqual(parseInstallOptions({ options: [{}] }), {
    options: [{ etymologies: false, downloadBytes: 0 }],
  });
  assert.throws(
    () => parseInstallOptions({ options: "none" }),
    /expected a list/,
  );
});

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

test("dictionary calls use the Companion procedures and their request bodies", async () => {
  await withStubbedFetch(
    () => jsonResponse({ installed: [], installs: [], sources: [] }),
    async (calls) => {
      await getDictionariesOverview("123456");
      await refreshDictionaries("123456", true);
      await installDictionary("123456", "reader-fr", true);
      await cancelInstall("123456", "reader-fr");
      await deleteDictionary("123456", "reader-fr");
      assert.deepEqual(
        calls.map((call) => call.url),
        [
          "/cadmus.api.public.v1.Dictionaries/GetOverview",
          "/cadmus.api.public.v1.Dictionaries/Refresh",
          "/cadmus.api.public.v1.Dictionaries/Install",
          "/cadmus.api.public.v1.Dictionaries/Cancel",
          "/cadmus.api.public.v1.Dictionaries/Delete",
        ],
      );
      assert.deepEqual(requestBody(calls[0]), {});
      assert.deepEqual(requestBody(calls[1]), { onlyIfDue: true });
      assert.deepEqual(requestBody(calls[2]), {
        id: "reader-fr",
        etymologies: true,
      });
      assert.deepEqual(requestBody(calls[3]), { id: "reader-fr" });
      assert.equal(calls[0]?.init.headers?.["Authorization"], "Bearer 123456");
    },
  );

  await withStubbedFetch(
    (url) => {
      if (url.endsWith("/GetInstallOptions")) return jsonResponse({});
      return jsonResponse({ dictionaries: [{ id: "reader-fr" }] });
    },
    async (calls) => {
      const listed = await listAvailableDictionaries("123456");
      assert.deepEqual(listed, [
        {
          id: "reader-fr",
          source: "unspecified",
          fromLanguage: "",
          toLanguage: "",
          headwords: 0,
          version: "",
          released: "",
          offersEtymologies: false,
          website: "",
          licence: "",
          kind: "unspecified",
        },
      ]);
      assert.deepEqual(await getInstallOptions("123456", "reader-fr"), []);
      assert.equal(
        calls[0]?.url,
        "/cadmus.api.public.v1.Dictionaries/ListAvailable",
      );
      assert.equal(
        calls[1]?.url,
        "/cadmus.api.public.v1.Dictionaries/GetInstallOptions",
      );
      assert.deepEqual(requestBody(calls[1]), { id: "reader-fr" });
    },
  );
});

test("dictionary requests keep Connect errors", async () => {
  await withStubbedFetch(
    () =>
      new Response(
        JSON.stringify({ code: "not_found", message: "no such id" }),
        {
          status: 404,
          headers: { "content-type": "application/json" },
        },
      ),
    async () => {
      await assert.rejects(deleteDictionary("123456", "missing"), (error) => {
        assert.equal(classifyCompanionFailure(error).kind, "visible");
        return true;
      });
    },
  );
});

test("languages the browser cannot name use the generated names", (context) => {
  context.mock.method(Intl.DisplayNames.prototype, "of", () => undefined);

  assert.equal(languageLabel("aa", "en"), "Afar");
  assert.equal(languageLabel("bo", "fr"), "tibétain");
  assert.equal(
    dictionaryName(
      { kind: "bilingual", fromLanguage: "aa", toLanguage: "grc" },
      "en",
      "Universal",
    ),
    "Afar → Ancient Greek",
  );
});

test("language names use the page locale and the native name", () => {
  assert.equal(languageLabel("fr", "en"), "French · français");
  assert.equal(languageLabel("fr", "fr"), "français");
  assert.equal(languageLabel("zz", "en"), "zz");
  assert.equal(
    dictionaryName(
      { kind: "monolingual", fromLanguage: "fr", toLanguage: "fr" },
      "en",
      "Universal",
    ),
    "French · français",
  );
  assert.equal(
    dictionaryName(
      { kind: "bilingual", fromLanguage: "es", toLanguage: "fr" },
      "en",
      "Universal",
    ),
    "Spanish → French",
  );
  assert.equal(
    dictionaryName(
      { kind: "universal", fromLanguage: "", toLanguage: "fr" },
      "en",
      "Universal",
    ),
    "Universal → French",
  );
  assert.equal(
    dictionaryName(
      { kind: "bilingual", fromLanguage: "es", toLanguage: "" },
      "en",
      "Universal",
    ),
    "",
  );
  assert.equal(availableName(entry(), "en", "Universal"), "French · français");
  const installed: InstalledDictionary = {
    id: "reader-de",
    source: "readerDictMonolingual",
    label: "German",
    fromLanguage: "de",
    toLanguage: "de",
    version: "",
    availableVersion: "",
    fileDate: "",
    availableFileDate: "",
    updateAvailable: false,
    sizeBytes: 0,
    etymologies: false,
    indexing: null,
    kind: "monolingual",
  };
  assert.equal(installedName(installed, "en", "Universal"), "German · Deutsch");
  assert.equal(
    installedName({ ...installed, fromLanguage: "" }, "en", "Universal"),
    "German",
  );
  assert.equal(
    installedName(
      { ...installed, source: "manual", label: "My words" },
      "en",
      "Universal",
    ),
    "My words",
  );
  assert.equal(
    installedName(
      {
        ...installed,
        source: "readerDictPaid",
        kind: "universal",
        fromLanguage: "",
        toLanguage: "fr",
      },
      "en",
      "Universal",
    ),
    "Universal → French",
  );
});

test("From and To filter the three scenarios of the spec", () => {
  const french = entry({ id: "reader-fr" });
  const spanishFrench = entry({
    id: "paid:es-fr",
    source: "readerDictPaid",
    fromLanguage: "es",
    toLanguage: "fr",
    kind: "bilingual",
  });
  const universalFrench = entry({
    id: "paid:all-fr",
    source: "readerDictPaid",
    fromLanguage: "",
    toLanguage: "fr",
    kind: "universal",
  });
  const frenchEnglish = entry({
    id: "paid:fr-en",
    source: "readerDictPaid",
    fromLanguage: "fr",
    toLanguage: "en",
    kind: "bilingual",
  });
  const entries = [french, spanishFrench, universalFrench, frenchEnglish];

  assert.deepEqual(
    filterAvailable(
      entries,
      { search: "", from: "es", to: "fr", source: "all" },
      "en",
      "Universal",
    ).map((item) => item.id),
    ["paid:es-fr", "paid:all-fr"],
  );
  assert.deepEqual(
    filterAvailable(
      entries,
      { search: "", from: "fr", to: null, source: "all" },
      "en",
      "Universal",
    ).map((item) => item.id),
    ["reader-fr", "paid:fr-en", "paid:all-fr"],
  );
  assert.deepEqual(
    filterAvailable(
      entries,
      { search: "", from: null, to: null, source: "readerDictPaid" },
      "en",
      "Universal",
    ).map((item) => item.id),
    ["paid:fr-en", "paid:es-fr", "paid:all-fr"],
  );
});

test("search covers both languages, native names and the Universal word", () => {
  const french = entry({ id: "reader-fr" });
  const spanishFrench = entry({
    id: "paid:es-fr",
    source: "readerDictPaid",
    fromLanguage: "es",
    toLanguage: "fr",
    kind: "bilingual",
  });
  const universalFrench = entry({
    id: "paid:all-fr",
    source: "readerDictPaid",
    fromLanguage: "",
    toLanguage: "fr",
    kind: "universal",
  });
  const entries = [french, spanishFrench, universalFrench];
  assert.match(availableSearchText(french, "en", "Universal"), /francais/);
  assert.deepEqual(
    filterAvailable(
      entries,
      { search: "Spanish", from: null, to: null, source: "all" },
      "en",
      "Universal",
    ).map((item) => item.id),
    ["paid:es-fr"],
  );
  assert.deepEqual(
    filterAvailable(
      entries,
      { search: "Spanish French", from: null, to: null, source: "all" },
      "en",
      "Universal",
    ).map((item) => item.id),
    ["paid:es-fr"],
  );
  assert.deepEqual(
    filterAvailable(
      entries,
      { search: "Universal", from: null, to: null, source: "all" },
      "en",
      "Universal",
    ).map((item) => item.id),
    ["paid:all-fr"],
  );
  assert.deepEqual(
    filterAvailable(
      entries,
      { search: "Universal French", from: null, to: null, source: "all" },
      "en",
      "Universal",
    ).map((item) => item.id),
    ["paid:all-fr"],
  );
  assert.deepEqual(
    filterAvailable(
      entries,
      { search: "Universel français", from: null, to: null, source: "all" },
      "fr",
      "Universel",
    ).map((item) => item.id),
    ["paid:all-fr"],
  );
  assert.deepEqual(
    filterAvailable(
      entries,
      { search: "francais", from: null, to: null, source: "all" },
      "en",
      "Universal",
    ).map((item) => item.id),
    ["reader-fr"],
  );
});

test("options, free first and prices match the contract", () => {
  const free = entry({ id: "reader-zu", fromLanguage: "zu", toLanguage: "zu" });
  const paid = entry({
    id: "paid:es-fr",
    source: "readerDictPaid",
    fromLanguage: "es",
    toLanguage: "fr",
    kind: "bilingual",
  });
  const universal = entry({
    id: "paid:all-fr",
    source: "readerDictPaid",
    fromLanguage: "",
    toLanguage: "fr",
    kind: "universal",
  });
  const entries = [paid, universal, free];
  assert.deepEqual(
    sortAvailable(entries, "en", "Universal").map((item) => item.id),
    ["reader-zu", "paid:es-fr", "paid:all-fr"],
  );
  assert.equal(isPaid(free), false);
  assert.equal(isPaid(paid), true);
  assert.equal(isPaid(entry({ source: "manual" })), false);
  assert.deepEqual(fromOptions(entries, "en"), ["es", "zu"]);
  assert.deepEqual(toOptions(entries, "en"), ["fr", "zu"]);
  assert.deepEqual(sourceOptions(entries), [
    "readerDictMonolingual",
    "readerDictPaid",
  ]);
  assert.equal(formatPrice({ cents: 499, currency: "EUR" }, "en"), "€4.99");
  assert.equal(formatPrice({ cents: 500, currency: "JPY" }, "en"), "¥500");
});

test("times use the 24-hour clock in every language", () => {
  const at = (hours: number, minutes: number) =>
    new Date(2026, 11, 28, hours, minutes).toISOString();
  assert.equal(formatTime(at(13, 5), "en"), "13:05");
  assert.equal(formatTime(at(0, 30), "en"), "00:30");
  assert.equal(formatTime(at(13, 5), "fr"), "13:05");
  assert.equal(formatTime("", "en"), "");
});

test("formatting helpers are locale aware", () => {
  const now = Date.parse("2026-12-22T12:00:00Z");
  assert.equal(formatAge("2026-12-22T11:55:00Z", "en", now), "5 minutes ago");
  assert.equal(formatAge("", "en", now), "");
  assert.equal(formatBytes(3_984_588), "3.8 MB");
  assert.equal(formatCount(142_000, "en"), "142,000");
  const timeZone = process.env.TZ;
  process.env.TZ = "America/New_York";
  try {
    assert.equal(formatDate("2026-12-01T00:00:00Z", "en"), "Dec 1, 2026");
    assert.equal(formatDate("2026-12-01", "en"), "Dec 1, 2026");
    assert.equal(new Date("2026-12-01").getDate(), 30);
    assert.equal(formatDataVersion("2026-12-01", "en"), "Dec 1, 2026");
    assert.equal(formatDataVersion("2026-12-01", "fr"), "1 déc. 2026");
    assert.equal(formatDataVersion("2024.09", "en"), "2024.09");
    assert.equal(formatDataVersion("", "en"), "");
  } finally {
    if (timeZone === undefined) delete process.env.TZ;
    else process.env.TZ = timeZone;
  }
});
