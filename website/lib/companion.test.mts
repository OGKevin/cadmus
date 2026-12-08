import assert from "node:assert/strict";
import test from "node:test";
import {
  addLibrary,
  classifyCompanionFailure,
  getFile,
  getSettings,
  isUnauthorized,
  parseSettingsDocument,
  removeLibrary,
  removeRefreshRateOverride,
  setIntermissionImage,
  setRefreshRateOverride,
  updateLibrary,
  updateSettings,
} from "./companion.ts";
import { shouldReplaceSessionToken } from "./companion-token.ts";

type FetchCall = { url: unknown; init: RequestInit };

function jsonResponse(value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

async function withStubbedFetch(
  respond: () => Response,
  run: (calls: FetchCall[]) => Promise<void>,
): Promise<void> {
  const calls: FetchCall[] = [];
  const original = globalThis.fetch;
  globalThis.fetch = (async (input: unknown, init?: RequestInit) => {
    calls.push({ url: input, init: init ?? {} });
    return respond();
  }) as typeof fetch;
  try {
    await run(calls);
  } finally {
    globalThis.fetch = original;
  }
}

function requestBody(call: FetchCall | undefined): unknown {
  assert.ok(call);
  assert.equal(typeof call.init.body, "string");
  return JSON.parse(String(call.init.body));
}

function fullDocument() {
  return {
    general: {
      locale: "en_US",
      autoShare: true,
      autoTime: false,
      ntpServer: "pool.ntp.org",
      autoFrontlight: true,
      autoFrontlightNightBrightness: 10,
      autoFrontlightManualCoordinates: { latitude: 52.5, longitude: 13.4 },
      wifiIdleTimeout: 30,
      buttonScheme: "BUTTON_SCHEME_NATURAL",
      keyboardLayout: "English",
      settingsRetention: 5,
      dbBackupRetention: 3,
      startupMode: "STARTUP_MODE_HOME",
    },
    power: {
      autoSuspend: 15,
      autoPowerOff: 3,
      sleepCover: true,
    },
    reader: {
      fontFamily: "Libertinus Serif",
      finished: "FINISHED_ACTION_NOTIFY",
      ditheredKinds: ["EXTENSION_PNG", "EXTENSION_JPG"],
      refreshRateRegular: 8,
      refreshRateInverted: 4,
      refreshRateOverrides: [
        { extension: "EXTENSION_PDF", regular: 2, inverted: 1 },
      ],
    },
    intermissions: {
      suspend: { builtin: "BUILTIN_IMAGE_LOGO" },
      powerOff: { path: "/mnt/onboard/off.png" },
      share: { builtin: "BUILTIN_IMAGE_BLANK" },
      fillColor: "#ffffff",
    },
    telemetry: {
      loggingEnabled: true,
      logLevel: "LOG_LEVEL_INFO",
      enableThirdPartyLog: false,
    },
    import: {
      syncMetadata: true,
      metadataKinds: ["EXTENSION_EPUB"],
      allowedKinds: ["EXTENSION_EPUB", "EXTENSION_PDF"],
    },
    libraries: [
      {
        name: "Books",
        path: "/mnt/onboard/books",
        finished: "LIBRARY_FINISHED_ACTION_INHERIT",
      },
    ],
    selectedLibrary: 0,
    available: {
      fontFamilies: ["Libertinus Serif"],
      keyboardLayouts: ["English"],
      locales: ["en_US"],
      autosleepModes: ["AUTOSLEEP_MODE_OFF", "AUTOSLEEP_MODE_MEM"],
    },
  };
}

function connectFrame(flags: number, payload: string): Uint8Array {
  const bytes = new TextEncoder().encode(payload);
  const frame = new Uint8Array(5 + bytes.length);
  frame[0] = flags;
  new DataView(frame.buffer).setUint32(1, bytes.length);
  frame.set(bytes, 5);
  return frame;
}

function streamResponse(frames: Uint8Array[]): Response {
  return new Response(new Blob(frames), {
    status: 200,
    headers: { "content-type": "application/connect+json" },
  });
}

test("parseSettingsDocument accepts a full document", () => {
  const document = parseSettingsDocument(fullDocument());
  assert.equal(document.general.locale, "en_US");
  assert.deepEqual(document.general.autoFrontlightManualCoordinates, {
    latitude: 52.5,
    longitude: 13.4,
  });
  assert.equal(document.power.autoSuspend, 15);
  assert.deepEqual(document.reader.ditheredKinds, [
    "EXTENSION_PNG",
    "EXTENSION_JPG",
  ]);
  assert.deepEqual(document.reader.refreshRateOverrides, [
    { extension: "EXTENSION_PDF", regular: 2, inverted: 1 },
  ]);
  assert.deepEqual(document.intermissions.suspend, {
    kind: "builtin",
    builtin: "BUILTIN_IMAGE_LOGO",
  });
  assert.deepEqual(document.intermissions.powerOff, {
    kind: "path",
    path: "/mnt/onboard/off.png",
  });
  assert.equal(document.telemetry.logLevel, "LOG_LEVEL_INFO");
  assert.deepEqual(document.import.allowedKinds, [
    "EXTENSION_EPUB",
    "EXTENSION_PDF",
  ]);
  assert.deepEqual(document.libraries, [
    {
      name: "Books",
      path: "/mnt/onboard/books",
      finished: "LIBRARY_FINISHED_ACTION_INHERIT",
    },
  ]);
  assert.equal(document.selectedLibrary, 0);
  assert.deepEqual(document.available.autosleepModes, [
    "AUTOSLEEP_MODE_OFF",
    "AUTOSLEEP_MODE_MEM",
  ]);
});

test("parseSettingsDocument rejects a wrong-typed field with an error", () => {
  const document = fullDocument();
  const wrong = {
    ...document,
    general: { ...document.general, autoShare: "yes" },
  };
  assert.throws(() => parseSettingsDocument(wrong), /autoShare/);
  assert.throws(() => parseSettingsDocument("nope"), /invalid/);
});

test("an absent optional field stays undefined", () => {
  const document = parseSettingsDocument(fullDocument());
  assert.equal(document.power.autosleepMode, undefined);
  assert.equal(document.power.indicateAutosleepLed, undefined);
  assert.equal(document.power.autosleepGrace, undefined);
  assert.equal(document.telemetry.otlpEndpoint, undefined);
});

test("updateSettings wraps extension sets and omits absent fields", async () => {
  await withStubbedFetch(
    () => jsonResponse(fullDocument()),
    async (calls) => {
      const document = await updateSettings("1234", {
        reader: { ditheredKinds: ["EXTENSION_PNG"], refreshRateRegular: 6 },
        import: {
          metadataKinds: ["EXTENSION_EPUB"],
          allowedKinds: ["EXTENSION_EPUB", "EXTENSION_PDF"],
        },
      });
      assert.equal(document.reader.fontFamily, "Libertinus Serif");
      const [call] = calls;
      assert.ok(call);
      assert.equal(call.url, "/cadmus.api.shared.v1.Settings/UpdateSettings");
      assert.deepEqual(requestBody(call), {
        reader: {
          ditheredKinds: { extensions: ["EXTENSION_PNG"] },
          refreshRateRegular: 6,
        },
        import: {
          metadataKinds: { extensions: ["EXTENSION_EPUB"] },
          allowedKinds: { extensions: ["EXTENSION_EPUB", "EXTENSION_PDF"] },
        },
      });
    },
  );

  await withStubbedFetch(
    () => jsonResponse(fullDocument()),
    async (calls) => {
      await updateSettings("1234", {
        reader: { fontFamily: "Serif" },
        import: { syncMetadata: false },
      });
      assert.deepEqual(requestBody(calls[0]), {
        reader: { fontFamily: "Serif" },
        import: { syncMetadata: false },
      });
    },
  );
});

test("setIntermissionImage sends builtin or path", async () => {
  await withStubbedFetch(
    () => jsonResponse(fullDocument()),
    async (calls) => {
      await setIntermissionImage("1234", "INTERMISSION_KIND_SUSPEND", {
        kind: "builtin",
        builtin: "BUILTIN_IMAGE_COVER",
      });
      await setIntermissionImage("1234", "INTERMISSION_KIND_SHARE", {
        kind: "path",
        path: "/mnt/onboard/share.png",
      });
      const [first, second] = calls;
      assert.ok(first);
      assert.equal(
        first.url,
        "/cadmus.api.shared.v1.Settings/SetIntermissionImage",
      );
      assert.deepEqual(requestBody(first), {
        kind: "INTERMISSION_KIND_SUSPEND",
        builtin: "BUILTIN_IMAGE_COVER",
      });
      assert.deepEqual(requestBody(second), {
        kind: "INTERMISSION_KIND_SHARE",
        path: "/mnt/onboard/share.png",
      });
    },
  );
});

test("refresh rate override calls return the parsed document", async () => {
  await withStubbedFetch(
    () => jsonResponse(fullDocument()),
    async (calls) => {
      const set = await setRefreshRateOverride("1234", {
        extension: "EXTENSION_PDF",
        regular: 2,
        inverted: 1,
      });
      const removed = await removeRefreshRateOverride("1234", "EXTENSION_PDF");
      assert.equal(set.reader.refreshRateRegular, 8);
      assert.equal(removed.reader.refreshRateInverted, 4);
      const [first, second] = calls;
      assert.ok(first);
      assert.ok(second);
      assert.equal(
        first.url,
        "/cadmus.api.shared.v1.Settings/SetRefreshRateOverride",
      );
      assert.deepEqual(requestBody(first), {
        extension: "EXTENSION_PDF",
        regular: 2,
        inverted: 1,
      });
      assert.equal(
        second.url,
        "/cadmus.api.shared.v1.Settings/RemoveRefreshRateOverride",
      );
      assert.deepEqual(requestBody(second), { extension: "EXTENSION_PDF" });
    },
  );
});

test("library calls send index and pathKey and return the document", async () => {
  await withStubbedFetch(
    () => jsonResponse(fullDocument()),
    async (calls) => {
      const added = await addLibrary("1234", {
        name: "Comics",
        path: "/mnt/onboard/comics",
      });
      const updated = await updateLibrary(
        "1234",
        { index: 0, pathKey: "/mnt/onboard/books" },
        { name: "Novels", finished: "LIBRARY_FINISHED_ACTION_CLOSE" },
      );
      const removed = await removeLibrary("1234", {
        index: 0,
        pathKey: "/mnt/onboard/books",
      });
      for (const document of [added, updated, removed]) {
        assert.equal(document.libraries[0]?.name, "Books");
      }
      const [add, update, remove] = calls;
      assert.ok(add);
      assert.ok(update);
      assert.ok(remove);
      assert.equal(add.url, "/cadmus.api.shared.v1.Settings/AddLibrary");
      assert.deepEqual(requestBody(add), {
        name: "Comics",
        path: "/mnt/onboard/comics",
      });
      assert.equal(update.url, "/cadmus.api.shared.v1.Settings/UpdateLibrary");
      assert.deepEqual(requestBody(update), {
        index: 0,
        pathKey: "/mnt/onboard/books",
        name: "Novels",
        finished: "LIBRARY_FINISHED_ACTION_CLOSE",
      });
      assert.equal(remove.url, "/cadmus.api.shared.v1.Settings/RemoveLibrary");
      assert.deepEqual(requestBody(remove), {
        index: 0,
        pathKey: "/mnt/onboard/books",
      });
    },
  );
});

test("getFile decodes framed connect streaming chunks", async () => {
  const response = streamResponse([
    connectFrame(
      0,
      JSON.stringify({ data: btoa("Hel"), contentType: "text/plain" }),
    ),
    connectFrame(0, JSON.stringify({ data: btoa("lo!") })),
    connectFrame(2, "{}"),
  ]);
  await withStubbedFetch(
    () => response,
    async (calls) => {
      const blob = await getFile("1234", "notes.txt");
      assert.equal(await blob.text(), "Hello!");
      assert.equal(blob.type, "text/plain");
      const [call] = calls;
      assert.ok(call);
      assert.equal(
        new Headers(call.init.headers).get("content-type"),
        "application/connect+json",
      );
      assert.ok(call.init.body instanceof Uint8Array);
      const request = call.init.body;
      const length = new DataView(request.buffer).getUint32(1);
      assert.deepEqual(
        JSON.parse(new TextDecoder().decode(request.subarray(5, 5 + length))),
        {
          path: "notes.txt",
        },
      );
    },
  );
});

test("getFile surfaces in-stream connect errors", async () => {
  const response = streamResponse([
    connectFrame(
      2,
      JSON.stringify({ error: { code: "not_found", message: "no such file" } }),
    ),
  ]);
  await withStubbedFetch(
    () => response,
    async () => {
      await assert.rejects(getFile("1234", "missing.txt"), /not_found/);
    },
  );
});

test("getFile keeps the content type of a zero-byte chunk", async () => {
  const response = streamResponse([
    connectFrame(0, JSON.stringify({ contentType: "image/png" })),
    connectFrame(2, "{}"),
  ]);
  await withStubbedFetch(
    () => response,
    async () => {
      const blob = await getFile("1234", "empty.png");
      assert.equal(blob.size, 0);
      assert.equal(blob.type, "image/png");
    },
  );
});

test("requests keep the Connect error message and status", async () => {
  await withStubbedFetch(
    () =>
      new Response(
        JSON.stringify({
          code: "internal",
          message: "library path is missing",
        }),
        { status: 500, headers: { "content-type": "application/json" } },
      ),
    async () => {
      await assert.rejects(getSettings("1234"), {
        message: "library path is missing",
        status: 500,
      });
    },
  );
});

test("401 responses keep the message and are reported as unauthorized", async () => {
  await withStubbedFetch(
    () =>
      new Response(
        JSON.stringify({ code: "unauthenticated", message: "bad token" }),
        { status: 401, headers: { "content-type": "application/json" } },
      ),
    async () => {
      await assert.rejects(
        getSettings("1234"),
        (error: unknown) =>
          isUnauthorized(error) &&
          error instanceof Error &&
          error.message === "bad token",
      );
    },
  );
});

test("playground token replaces blank and previously prefilled values only", () => {
  assert.equal(shouldReplaceSessionToken("", null), true);
  assert.equal(shouldReplaceSessionToken("  ", "old"), true);
  assert.equal(shouldReplaceSessionToken(undefined, null), true);
  assert.equal(shouldReplaceSessionToken("old", "old"), true);
  assert.equal(shouldReplaceSessionToken("typed", "old"), false);
  assert.equal(shouldReplaceSessionToken("typed", null), false);
});

test("401 failures are unauthorized and other failures keep their message", () => {
  assert.deepEqual(
    classifyCompanionFailure(
      Object.assign(new Error("Token rejected"), { status: 401 }),
    ),
    { kind: "unauthorized" },
  );
  assert.deepEqual(
    classifyCompanionFailure(new Error("Library path is missing")),
    {
      kind: "visible",
      message: "Library path is missing",
    },
  );
  assert.deepEqual(classifyCompanionFailure("Companion is offline"), {
    kind: "visible",
    message: "Companion is offline",
  });
});
