import assert from "node:assert/strict";
import test from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import {
  addLibrary,
  attachPinGate,
  checkPin,
  classifyCompanionFailure,
  companionErrorCode,
  confirmPin,
  currentPinSession,
  downloadLogs,
  getFile,
  getSettings,
  isServedByDevice,
  isUnauthorized,
  installOta,
  listLogs,
  markPinRejected,
  parseSettingsDocument,
  parseOtaBuild,
  parseOtaBuildStatus,
  parseOtaInstallResponse,
  parseOtaMainBranch,
  parseOtaOverview,
  parseOtaPullRequest,
  parseOtaPullRequestList,
  parseOtaSignIn,
  parseOtaStableRelease,
  probeDevice,
  readLogPage,
  removeLibrary,
  removeRefreshRateOverride,
  setIntermissionImage,
  setRefreshRateOverride,
  startPinSession,
  summarizeLog,
  updateLibrary,
  updateSettings,
  watchCompanion,
  type CompanionEvent,
  type LogDownloadEvent,
  type LogSummary,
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
  respond: (init: RequestInit) => Response | Promise<Response>,
  run: (calls: FetchCall[]) => Promise<void>,
): Promise<void> {
  const calls: FetchCall[] = [];
  const original = globalThis.fetch;
  globalThis.fetch = (async (input: unknown, init?: RequestInit) => {
    calls.push({ url: input, init: init ?? {} });
    return respond(init ?? {});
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
      assert.match(blob.type, /^text\/plain(?:;charset=utf-8)?$/);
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

test("log list parses run and launcher logs with proto3 defaults", async () => {
  await withStubbedFetch(
    () =>
      jsonResponse({
        logs: [
          {
            id: "run-1",
            kind: "LOG_KIND_RUN",
            name: "cadmus-r1.json",
            size: "2048",
            modified: "2025-11-14T22:13:20Z",
            started: "2025-11-14T22:13:19Z",
            current: true,
            runId: "r1",
          },
          {
            id: "launcher",
            kind: "LOG_KIND_LAUNCHER",
            name: "info.log",
            size: 10,
            modified: "2025-11-14T21:13:20.000000Z",
          },
        ],
      }),
    async (calls) => {
      assert.deepEqual(await listLogs("1234"), [
        {
          id: "run-1",
          kind: "run",
          name: "cadmus-r1.json",
          size: 2048,
          modified: "2025-11-14T22:13:20Z",
          started: "2025-11-14T22:13:19Z",
          current: true,
          runId: "r1",
        },
        {
          id: "launcher",
          kind: "launcher",
          name: "info.log",
          size: 10,
          modified: "2025-11-14T21:13:20.000000Z",
          started: "",
          current: false,
          runId: "",
        },
      ]);
      const [call] = calls;
      assert.ok(call);
      assert.equal(call.url, "/cadmus.api.public.v1.Logs/List");
    },
  );
});

test("log reads send level names, targets, direction and cursor", async () => {
  await withStubbedFetch(
    () =>
      jsonResponse({
        lines: [{ offset: "5", text: "hi", cutFrom: "9000" }],
        start: "5",
        end: "7",
        scannedTo: "7",
        size: "100",
        partial: true,
      }),
    async (calls) => {
      const page = await readLogPage("1234", {
        logId: "run-1",
        fromEnd: false,
        cursor: 5,
        direction: "backward",
        limit: 200,
        filter: {
          levels: ["warn", "error"],
          targets: ["cadmus", "cadmus_core::device"],
          hiddenTargets: ["cadmus_core::noise"],
          fields: [
            { key: "path", match: "is", value: "/a" },
            { key: "path", match: "isNot", value: "/b" },
            { key: "target", match: "present", value: "" },
          ],
          text: "",
        },
      });
      assert.deepEqual(page, {
        lines: [{ offset: 5, text: "hi", cutFrom: 9000 }],
        start: 5,
        end: 7,
        scannedTo: 7,
        size: 100,
        partial: true,
      });
      const [call] = calls;
      assert.ok(call);
      assert.deepEqual(JSON.parse(String(call.init.body)), {
        logId: "run-1",
        fromEnd: false,
        cursor: 5,
        direction: "READ_DIRECTION_BACKWARD",
        limit: 200,
        filter: {
          levels: ["LOG_LEVEL_WARN", "LOG_LEVEL_ERROR"],
          targets: ["cadmus", "cadmus_core::device"],
          text: "",
          fields: [
            { key: "path", match: "FIELD_MATCH_IS", value: "/a" },
            { key: "path", match: "FIELD_MATCH_IS_NOT", value: "/b" },
            { key: "target", match: "FIELD_MATCH_PRESENT", value: "" },
          ],
          hiddenTargets: ["cadmus_core::noise"],
        },
      });
    },
  );
});

test("log reads pass the abort signal and reject when it aborts", async () => {
  const request = {
    logId: "run-1",
    fromEnd: false,
    cursor: 0,
    direction: "forward" as const,
    limit: 200,
    filter: {
      levels: [],
      targets: [],
      hiddenTargets: [],
      fields: [],
      text: "",
    },
  };
  const preAborted = new AbortController();
  preAborted.abort();
  await withStubbedFetch(
    () => jsonResponse({}),
    async (calls) => {
      await assert.rejects(readLogPage("1234", request, preAborted.signal));
      assert.equal(calls.length, 0);
    },
  );
  const controller = new AbortController();
  await withStubbedFetch(
    (init) =>
      new Promise<Response>((_, reject) => {
        init.signal?.addEventListener(
          "abort",
          () => reject(new DOMException("Aborted", "AbortError")),
          { once: true },
        );
        controller.abort();
      }),
    async (calls) => {
      await assert.rejects(readLogPage("1234", request, controller.signal));
      assert.equal(calls.length, 1);
      assert.equal(calls[0].init.signal, controller.signal);
    },
  );
});

test("summary streams cumulative snapshots", async () => {
  const response = streamResponse([
    connectFrame(
      0,
      JSON.stringify({ lines: "10", scanned: "100", size: "100" }),
    ),
    connectFrame(
      0,
      JSON.stringify({
        targets: [{ target: "cadmus::app", lines: "7" }],
        levels: [{ level: "LOG_LEVEL_WARN", lines: "3" }],
        fields: [{ key: "path", lines: "5" }],
        lines: "10",
        firstTimestamp: "2025-01-01T00:00:00Z",
        lastTimestamp: "2025-01-01T00:00:09Z",
        scanned: "100",
        size: "100",
        done: true,
      }),
    ),
    connectFrame(2, "{}"),
  ]);
  const snapshots: LogSummary[] = [];
  await withStubbedFetch(
    () => response,
    async () => {
      await summarizeLog("1234", "run-1", (summary) => snapshots.push(summary));
    },
  );
  assert.deepEqual(snapshots, [
    {
      targets: [],
      levels: [],
      fields: [],
      lines: 10,
      firstTimestamp: "",
      lastTimestamp: "",
      scanned: 100,
      size: 100,
      done: false,
    },
    {
      targets: [{ target: "cadmus::app", lines: 7 }],
      levels: [{ level: "warn", lines: 3 }],
      fields: [{ key: "path", lines: 5 }],
      lines: 10,
      firstTimestamp: "2025-01-01T00:00:00Z",
      lastTimestamp: "2025-01-01T00:00:09Z",
      scanned: 100,
      size: 100,
      done: true,
    },
  ]);
});

test("summary rejects unknown log levels", async () => {
  const response = streamResponse([
    connectFrame(
      0,
      JSON.stringify({ levels: [{ level: "LOG_LEVEL_FATAL", lines: "1" }] }),
    ),
    connectFrame(2, "{}"),
  ]);
  await withStubbedFetch(
    () => response,
    async () => {
      await assert.rejects(
        summarizeLog("1234", "run-1", () => {}),
        /LOG_LEVEL_FATAL/,
      );
    },
  );
});

test("download sends the ids and keeps the zip file name", async () => {
  const response = streamResponse([
    connectFrame(
      0,
      JSON.stringify({
        read: "3",
        total: "6",
        data: btoa("abc"),
        fileName: "cadmus-logs-20250101T000000Z.zip",
      }),
    ),
    connectFrame(
      0,
      JSON.stringify({ read: "6", total: "6", data: btoa("def") }),
    ),
    connectFrame(0, JSON.stringify({ read: "6", total: "6" })),
    connectFrame(2, "{}"),
  ]);
  const events: LogDownloadEvent[] = [];
  await withStubbedFetch(
    () => response,
    async (calls) => {
      await downloadLogs("1234", ["run-1"], (event) => events.push(event));
      const [call] = calls;
      assert.ok(call);
      assert.equal(call.url, "/cadmus.api.public.v1.Logs/Download");
      const request = call.init.body as Uint8Array;
      const length = new DataView(request.buffer).getUint32(1);
      assert.deepEqual(
        JSON.parse(new TextDecoder().decode(request.subarray(5, 5 + length))),
        { logIds: ["run-1"] },
      );
    },
  );
  assert.deepEqual(
    events.map((event) => [
      event.read,
      event.total,
      new TextDecoder().decode(event.data),
      event.fileName,
    ]),
    [
      [3, 6, "abc", "cadmus-logs-20250101T000000Z.zip"],
      [6, 6, "def", ""],
      [6, 6, "", ""],
    ],
  );
});

test("summarize sends one framed request to the Summarize method", async () => {
  const response = streamResponse([connectFrame(2, "{}")]);
  await withStubbedFetch(
    () => response,
    async (calls) => {
      await summarizeLog("1234", "run-1", () => {});
      const [call] = calls;
      assert.ok(call);
      assert.equal(call.url, "/cadmus.api.public.v1.Logs/Summarize");
      const request = call.init.body as Uint8Array;
      const length = new DataView(request.buffer).getUint32(1);
      assert.deepEqual(
        JSON.parse(new TextDecoder().decode(request.subarray(5, 5 + length))),
        { logId: "run-1" },
      );
    },
  );
});

function chunkedResponse(chunks: Uint8Array[]): Response {
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(chunk);
      controller.close();
    },
  });
  return new Response(stream, {
    status: 200,
    headers: { "content-type": "application/connect+json" },
  });
}

function splitBytes(bytes: Uint8Array, cuts: number[]): Uint8Array[] {
  const parts: Uint8Array[] = [];
  let start = 0;
  for (const cut of cuts) {
    parts.push(bytes.slice(start, cut));
    start = cut;
  }
  parts.push(bytes.slice(start));
  return parts;
}

test("frames split across chunks are reassembled", async () => {
  const first = connectFrame(0, JSON.stringify({ lines: "3", scanned: "5" }));
  const end = connectFrame(2, "{}");
  const bytes = new Uint8Array(first.length + end.length);
  bytes.set(first);
  bytes.set(end, first.length);
  const response = chunkedResponse(
    splitBytes(bytes, [2, 5, first.length - 3, first.length + 1]),
  );
  const snapshots: LogSummary[] = [];
  await withStubbedFetch(
    () => response,
    async () => {
      await summarizeLog("1234", "run-1", (summary) => snapshots.push(summary));
    },
  );
  assert.deepEqual(
    snapshots.map((summary) => [summary.lines, summary.scanned]),
    [[3, 5]],
  );
});

test("an unauthenticated end-of-stream frame is unauthorized", async () => {
  const response = streamResponse([
    connectFrame(
      2,
      JSON.stringify({
        error: { code: "unauthenticated", message: "wrong code" },
      }),
    ),
  ]);
  await withStubbedFetch(
    () => response,
    async () => {
      await assert.rejects(
        summarizeLog("1234", "run-1", () => {}),
        (error: unknown) =>
          isUnauthorized(error) &&
          companionErrorCode(error) === "unauthenticated",
      );
    },
  );
});

test("a stream with the wrong content type fails", async () => {
  const response = new Response(JSON.stringify({ done: true }), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
  await withStubbedFetch(
    () => response,
    async () => {
      await assert.rejects(
        downloadLogs("1234", ["run-1"], () => {}),
        /content type/,
      );
    },
  );
});

test("a parse failure cancels the stream reader", async () => {
  let cancelled = false;
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(
        connectFrame(
          0,
          JSON.stringify({
            levels: [{ level: "LOG_LEVEL_FATAL", lines: "1" }],
          }),
        ),
      );
    },
    cancel() {
      cancelled = true;
    },
  });
  const response = new Response(stream, {
    status: 200,
    headers: { "content-type": "application/connect+json" },
  });
  await withStubbedFetch(
    () => response,
    async () => {
      await assert.rejects(
        summarizeLog("1234", "run-1", () => {}),
        /LOG_LEVEL_FATAL/,
      );
    },
  );
  assert.equal(cancelled, true);
});

test("busy stream errors keep the resource_exhausted code", async () => {
  const response = streamResponse([
    connectFrame(
      2,
      JSON.stringify({
        error: {
          code: "resource_exhausted",
          message: "another download is running",
        },
      }),
    ),
  ]);
  await withStubbedFetch(
    () => response,
    async () => {
      await assert.rejects(
        downloadLogs("1234", ["run-1"], () => {}),
        (error: unknown) => companionErrorCode(error) === "resource_exhausted",
      );
    },
  );
});

test("unary errors keep the Connect code and message", async () => {
  await withStubbedFetch(
    () =>
      new Response(
        JSON.stringify({ code: "resource_exhausted", message: "busy" }),
        { status: 429, headers: { "content-type": "application/json" } },
      ),
    async () => {
      await assert.rejects(
        listLogs("1234"),
        (error: unknown) =>
          companionErrorCode(error) === "resource_exhausted" &&
          error instanceof Error &&
          error.message === "busy",
      );
    },
  );
});

test("build status parses every state and tolerates bad fields", () => {
  assert.deepEqual(
    parseOtaBuildStatus({
      state: "BUILD_STATE_BUILDING",
      runId: "42",
      stepsDone: 11,
      stepsTotal: 18,
      started: "2026-11-28T10:00:00Z",
    }),
    {
      state: "building",
      runId: 42,
      stepsDone: 11,
      stepsTotal: 18,
      started: "2026-11-28T10:00:00Z",
      finished: "",
      reason: "unspecified",
    },
  );
  assert.deepEqual(parseOtaBuildStatus({ state: "BUILD_STATE_NONE" }), {
    state: "none",
    runId: 0,
    stepsDone: 0,
    stepsTotal: 0,
    started: "",
    finished: "",
    reason: "unspecified",
  });
  assert.deepEqual(
    parseOtaBuildStatus({
      state: "BUILD_STATE_BROKEN",
      runId: -1,
      stepsDone: "eleven",
      stepsTotal: {},
      started: 5,
      finished: [],
      reason: 3,
    }),
    {
      state: "unspecified",
      runId: 0,
      stepsDone: 0,
      stepsTotal: 0,
      started: "",
      finished: "",
      reason: "unspecified",
    },
  );
  assert.equal(parseOtaBuildStatus(null).state, "unspecified");
});

test("build parses a run and tolerates a wrong type", () => {
  assert.deepEqual(
    parseOtaBuild({
      runId: "7",
      headSha: "bead123",
      finished: "2026-11-28T09:00:00Z",
    }),
    { runId: 7, headSha: "bead123", finished: "2026-11-28T09:00:00Z" },
  );
  assert.deepEqual(parseOtaBuild(undefined), {
    runId: 0,
    headSha: "",
    finished: "",
  });
  assert.deepEqual(parseOtaBuild("bead123"), {
    runId: 0,
    headSha: "",
    finished: "",
  });
});

test("stable release and main branch parse their status and fallback", () => {
  assert.deepEqual(
    parseOtaStableRelease({ tag: "v0.13.0", comparison: "COMPARISON_NEWER" }),
    { tag: "v0.13.0", comparison: "newer" },
  );
  assert.deepEqual(parseOtaStableRelease({}), {
    tag: "",
    comparison: "unspecified",
  });
  assert.deepEqual(parseOtaStableRelease({ tag: 13 }), {
    tag: "",
    comparison: "unspecified",
  });

  const branch = parseOtaMainBranch({
    headSha: "c0ffee1",
    commit: "Merge #427",
    status: { state: "BUILD_STATE_BUILDING", stepsDone: 6, stepsTotal: 18 },
    latestReady: { runId: "9", headSha: "bead123" },
  });
  assert.equal(branch.headSha, "c0ffee1");
  assert.equal(branch.status.state, "building");
  assert.deepEqual(branch.latestReady, {
    runId: 9,
    headSha: "bead123",
    finished: "",
  });
  assert.deepEqual(parseOtaMainBranch({ latestReady: "bead123" }), {
    headSha: "",
    commit: "",
    status: {
      state: "unspecified",
      runId: 0,
      stepsDone: 0,
      stepsTotal: 0,
      started: "",
      finished: "",
      reason: "unspecified",
    },
    latestReady: null,
  });
});

test("overview parses signed-in data and defaults when fields are missing", () => {
  const overview = parseOtaOverview({
    installedVersion: "v0.12.0-31-gbead123",
    signedIn: true,
    stable: { tag: "v0.13.0", comparison: "COMPARISON_NEWER" },
    mainBranch: {
      headSha: "c0ffee1",
      commit: "Merge #427",
      status: { state: "BUILD_STATE_READY", runId: "12", finished: "now" },
    },
  });
  assert.equal(overview.installedVersion, "v0.12.0-31-gbead123");
  assert.equal(overview.signedIn, true);
  assert.equal(overview.stable?.comparison, "newer");
  assert.equal(overview.mainBranch?.status.state, "ready");
  assert.equal(overview.mainBranch?.latestReady, null);

  assert.deepEqual(parseOtaOverview({ signedIn: false }), {
    installedVersion: "",
    signedIn: false,
    stable: null,
    mainBranch: null,
  });
  assert.deepEqual(
    parseOtaOverview({
      installedVersion: 12,
      signedIn: "yes",
      stable: [],
      mainBranch: 4,
    }),
    {
      installedVersion: "",
      signedIn: false,
      stable: null,
      mainBranch: null,
    },
  );
});

test("pull requests parse badges, state and build status", () => {
  const pr = parseOtaPullRequest({
    number: "412",
    title: "Add Dutch hyphenation",
    author: "reader-nl",
    fork: true,
    draft: true,
    state: "PULL_REQUEST_STATE_CLOSED",
    updated: "2026-11-28T09:00:00Z",
    headSha: "77c0de1",
    description: "From a fork.",
    url: "https://github.com/OGKevin/cadmus/pull/412",
  });
  assert.equal(pr.number, 412);
  assert.equal(pr.fork, true);
  assert.equal(pr.draft, true);
  assert.equal(pr.state, "closed");
  assert.equal(pr.status.state, "unspecified");

  assert.deepEqual(parseOtaPullRequest({ title: 412 }), {
    number: 0,
    title: "",
    author: "",
    fork: false,
    draft: false,
    state: "unspecified",
    updated: "",
    headSha: "",
    description: "",
    url: "",
    status: {
      state: "unspecified",
      runId: 0,
      stepsDone: 0,
      stepsTotal: 0,
      started: "",
      finished: "",
      reason: "unspecified",
    },
  });
});

test("pull request list parses pages and tolerates a bad body", () => {
  const list = parseOtaPullRequestList({
    pullRequests: [{ number: 1, title: "One" }],
    hasMore: true,
  });
  assert.equal(list.pullRequests.length, 1);
  assert.equal(list.pullRequests[0]?.title, "One");
  assert.equal(list.hasMore, true);

  assert.deepEqual(parseOtaPullRequestList({ pullRequests: [{}] }), {
    pullRequests: [parseOtaPullRequest({})],
    hasMore: false,
  });
  assert.deepEqual(parseOtaPullRequestList("nope"), {
    pullRequests: [],
    hasMore: false,
  });
});

test("sign-in parses pending and tolerates bad fields", () => {
  assert.deepEqual(
    parseOtaSignIn({
      state: "SIGN_IN_STATE_PENDING",
      userCode: "WDJB-MJHT",
      verificationUri: "https://github.com/login/device",
      expiresAt: "2026-11-28T10:15:00Z",
    }),
    {
      state: "pending",
      userCode: "WDJB-MJHT",
      verificationUri: "https://github.com/login/device",
      expiresAt: "2026-11-28T10:15:00Z",
      message: "",
    },
  );
  assert.deepEqual(parseOtaSignIn({}), {
    state: "unspecified",
    userCode: "",
    verificationUri: "",
    expiresAt: "",
    message: "",
  });
  assert.deepEqual(
    parseOtaSignIn({ state: "SIGN_IN_STATE_PENDING", userCode: 123 }),
    {
      state: "pending",
      userCode: "",
      verificationUri: "",
      expiresAt: "",
      message: "",
    },
  );
  assert.deepEqual(
    parseOtaSignIn({ state: "SIGN_IN_STATE_WAT", userCode: 42 }),
    {
      state: "unspecified",
      userCode: "",
      verificationUri: "",
      expiresAt: "",
      message: "",
    },
  );
});

test("install response parses the failed checks and tolerates bad fields", () => {
  assert.deepEqual(
    parseOtaInstallResponse({
      result: "INSTALL_RESULT_INSUFFICIENT_SPACE",
      requiredBytes: "1048576",
      availableBytes: 1024,
    }),
    {
      result: "insufficientSpace",
      requiredBytes: 1_048_576,
      availableBytes: 1024,
    },
  );
  assert.deepEqual(parseOtaInstallResponse({}), {
    result: "unspecified",
    requiredBytes: 0,
    availableBytes: 0,
  });
  assert.deepEqual(
    parseOtaInstallResponse({
      result: "INSTALL_RESULT_MAYBE",
      requiredBytes: -1,
    }),
    { result: "unspecified", requiredBytes: 0, availableBytes: 0 },
  );
});

test("install posts the confirmed exact Build", async () => {
  await withStubbedFetch(
    () => jsonResponse({ result: "INSTALL_RESULT_OK" }),
    async (calls) => {
      const response = await installOta("1234", {
        kind: "pullRequest",
        number: 412,
        runId: 99,
        headSha: "77c0de1",
      });
      assert.equal(response.result, "ok");
      await installOta("1234", { kind: "stable", tag: "v0.13.0" });
      assert.deepEqual(
        calls.map((call) => [call.url, call.init.body]),
        [
          [
            "/cadmus.api.public.v1.Ota/Install",
            JSON.stringify({
              pullRequest: {
                number: 412,
                runId: 99,
                headSha: "77c0de1",
              },
            }),
          ],
          [
            "/cadmus.api.public.v1.Ota/Install",
            JSON.stringify({ stable: { tag: "v0.13.0" } }),
          ],
        ],
      );
    },
  );
});

test("watch sends no PIN and parses status, keep-alive, and goodbye events", async () => {
  const response = streamResponse([
    connectFrame(
      0,
      JSON.stringify({
        status: {
          version: { major: 0, minor: 12, patch: 0 },
          hostname: "kobo",
          locale: "LOCALE_EN_US",
        },
      }),
    ),
    connectFrame(0, JSON.stringify({ keepAlive: {} })),
    connectFrame(
      0,
      JSON.stringify({ goodbye: { reason: "GOODBYE_REASON_SLEEP" } }),
    ),
    connectFrame(2, "{}"),
  ]);
  const events: CompanionEvent[] = [];
  await withStubbedFetch(
    () => response,
    async (calls) => {
      await watchCompanion((event) => events.push(event));
      assert.equal(calls[0].url, "/cadmus.api.public.v1.Status/Watch");
      assert.equal(
        new Headers(calls[0].init.headers).has("authorization"),
        false,
      );
    },
  );
  assert.deepEqual(events, [
    {
      kind: "status",
      status: { version: "v0.12.0", hostname: "kobo", locale: "en-us" },
    },
    { kind: "keepAlive" },
    { kind: "goodbye", reason: "sleep" },
  ]);
});

test("watch rejects a status event without version or hostname", async () => {
  const cases = [
    { status: { hostname: "kobo", locale: "LOCALE_EN_US" } },
    {
      status: {
        version: { major: 0, minor: 12, patch: 0 },
        hostname: "",
        locale: "LOCALE_EN_US",
      },
    },
  ];
  for (const body of cases) {
    await withStubbedFetch(
      () =>
        streamResponse([
          connectFrame(0, JSON.stringify(body)),
          connectFrame(2, "{}"),
        ]),
      async () => {
        await assert.rejects(watchCompanion(() => {}));
      },
    );
  }
});

test("isServedByDevice accepts a device status without an authorization header", async () => {
  await withStubbedFetch(
    () =>
      new Response(
        JSON.stringify({
          version: { major: 0, minor: 12, patch: 0 },
          hostname: "kobo",
          locale: "LOCALE_EN_US",
        }),
        {
          status: 200,
          headers: { "content-type": "Application/JSON; charset=utf-8" },
        },
      ),
    async (calls) => {
      assert.equal(await isServedByDevice(new AbortController().signal), true);
      assert.equal(calls.length, 1);
      assert.equal(calls[0].url, "/cadmus.api.public.v1.Status/GetStatus");
      assert.equal(calls[0].init.method, "POST");
      assert.equal(calls[0].init.body, "{}");
      assert.equal(
        new Headers(calls[0].init.headers).has("authorization"),
        false,
      );
    },
  );
});

test("isServedByDevice detects a device without AbortSignal.any", async () => {
  const any = Object.getOwnPropertyDescriptor(AbortSignal, "any");
  Reflect.deleteProperty(AbortSignal, "any");
  try {
    assert.equal("any" in AbortSignal, false);
    await withStubbedFetch(
      () =>
        jsonResponse({
          version: { major: 0, minor: 12, patch: 0 },
          hostname: "kobo",
        }),
      async (calls) => {
        assert.equal(
          await isServedByDevice(new AbortController().signal),
          true,
        );
        assert.equal(calls.length, 1);
      },
    );
  } finally {
    if (any) Object.defineProperty(AbortSignal, "any", any);
  }
});

test("isServedByDevice fails closed on non-device responses", async () => {
  const responses = [
    () => new Response("", { status: 405 }),
    () =>
      new Response("<html></html>", {
        status: 200,
        headers: { "content-type": "text/html" },
      }),
    () => jsonResponse({}),
    () =>
      jsonResponse({
        version: { major: 0, minor: 12, patch: 0 },
        hostname: "",
      }),
  ];
  for (const respond of responses) {
    await withStubbedFetch(respond, async () => {
      assert.equal(await isServedByDevice(new AbortController().signal), false);
    });
  }
});

test("isServedByDevice returns false on network error and caller abort", async () => {
  await withStubbedFetch(
    () => {
      throw new TypeError("network error");
    },
    async () => {
      assert.equal(await isServedByDevice(new AbortController().signal), false);
    },
  );
  const aborted = new AbortController();
  aborted.abort();
  await withStubbedFetch(
    () => jsonResponse({ version: {}, hostname: "kobo" }),
    async (calls) => {
      assert.equal(await isServedByDevice(aborted.signal), false);
      assert.equal(calls.length, 0);
    },
  );
  const controller = new AbortController();
  await withStubbedFetch(
    (init) =>
      new Promise<Response>((_, reject) => {
        init.signal?.addEventListener(
          "abort",
          () => reject(new DOMException("Aborted", "AbortError")),
          { once: true },
        );
        controller.abort();
      }),
    async (calls) => {
      assert.equal(await isServedByDevice(controller.signal), false);
      assert.equal(calls[0].init.signal?.aborted, true);
    },
  );
});

test("isServedByDevice returns false when the device does not answer in time", async () => {
  await withStubbedFetch(
    (init) =>
      new Promise<Response>((_, reject) => {
        const signal = init.signal;
        const abort = () => reject(new DOMException("Aborted", "AbortError"));
        if (signal?.aborted) abort();
        else signal?.addEventListener("abort", abort, { once: true });
      }),
    async (calls) => {
      const started = Date.now();
      assert.equal(await isServedByDevice(new AbortController().signal), false);
      assert.ok(Date.now() - started >= 2500);
      assert.equal(calls.length, 1);
      assert.equal(calls[0].init.signal?.aborted, true);
    },
  );
});

test("probeDevice rejects on network error, abort and 503", async () => {
  await withStubbedFetch(
    () => {
      throw new TypeError("network error");
    },
    async () => {
      await assert.rejects(probeDevice(new AbortController().signal));
    },
  );
  const preAborted = new AbortController();
  preAborted.abort();
  await withStubbedFetch(
    () => jsonResponse({ version: {}, hostname: "kobo" }),
    async (calls) => {
      await assert.rejects(probeDevice(preAborted.signal));
      assert.equal(calls.length, 0);
    },
  );
  const controller = new AbortController();
  await withStubbedFetch(
    (init) =>
      new Promise<Response>((_, reject) => {
        init.signal?.addEventListener(
          "abort",
          () => reject(new DOMException("Aborted", "AbortError")),
          { once: true },
        );
        controller.abort();
      }),
    async (calls) => {
      await assert.rejects(probeDevice(controller.signal));
      assert.equal(calls[0].init.signal?.aborted, true);
    },
  );
  await withStubbedFetch(
    () => new Response("", { status: 503 }),
    async () => {
      await assert.rejects(probeDevice(new AbortController().signal));
    },
  );
});

test("probeDevice resolves false on 404, 405, HTML and invalid bodies", async () => {
  const responses: (() => Response)[] = [
    () => new Response("", { status: 404 }),
    () => new Response("", { status: 405 }),
    () =>
      new Response("<html></html>", {
        status: 200,
        headers: { "content-type": "text/html" },
      }),
    () =>
      new Response("{", {
        status: 200,
        headers: { "content-type": "application/json" },
      }),
    () => jsonResponse({}),
  ];
  for (const respond of responses) {
    await withStubbedFetch(respond, async () => {
      assert.equal(await probeDevice(new AbortController().signal), false);
    });
  }
});

test("probeDevice rejects when the body read fails", async () => {
  const response = {
    ok: true,
    status: 200,
    headers: new Headers({ "content-type": "application/json" }),
    json: () => Promise.reject(new TypeError("stream failed")),
  } as unknown as Response;
  await withStubbedFetch(
    () => response,
    async () => {
      await assert.rejects(probeDevice(new AbortController().signal));
    },
  );
});

test("watch maps every goodbye reason and keeps unknown ones unspecified", async () => {
  const reasons = [
    "GOODBYE_REASON_STOPPED",
    "GOODBYE_REASON_SLEEP",
    "GOODBYE_REASON_PIN_LOCKOUT",
    "GOODBYE_REASON_USB_SHARE",
    "GOODBYE_REASON_OTA_HAND_OFF",
    "GOODBYE_REASON_UNSPECIFIED",
    "GOODBYE_REASON_FROM_THE_FUTURE",
    "constructor",
  ];
  const response = streamResponse([
    ...reasons.map((reason) =>
      connectFrame(0, JSON.stringify({ goodbye: { reason } })),
    ),
    connectFrame(2, "{}"),
  ]);
  const events: CompanionEvent[] = [];
  await withStubbedFetch(
    () => response,
    async () => {
      await watchCompanion((event) => events.push(event));
    },
  );
  assert.deepEqual(
    events.map((event) => event.kind === "goodbye" && event.reason),
    [
      "stopped",
      "sleep",
      "pinLockout",
      "usbShare",
      "otaHandOff",
      "unspecified",
      "unspecified",
      "unspecified",
    ],
  );
});

test("checkPin posts the PIN and reports a wrong PIN as unauthorized", async () => {
  await withStubbedFetch(
    () => jsonResponse({}),
    async (calls) => {
      await checkPin("123456");
      assert.equal(calls[0].url, "/cadmus.api.public.v1.Status/CheckPin");
      assert.equal(
        new Headers(calls[0].init.headers).get("authorization"),
        "Bearer 123456",
      );
    },
  );
  await withStubbedFetch(
    () =>
      new Response(
        JSON.stringify({ code: "unauthenticated", message: "bad" }),
        {
          status: 401,
          headers: { "content-type": "application/json" },
        },
      ),
    async () => {
      await assert.rejects(checkPin("000000"), isUnauthorized);
    },
  );
});

test("requests wait until the PIN is confirmed", async () => {
  await withStubbedFetch(
    () => jsonResponse(fullDocument()),
    async (calls) => {
      const detach = attachPinGate();
      try {
        const pending = getSettings("1234");
        await sleep(0);
        assert.equal(calls.length, 0);
        confirmPin("1234", currentPinSession());
        await pending;
        assert.equal(calls.length, 1);
      } finally {
        detach();
      }
    },
  );
});

test("a new device session waits for a new CheckPin", async () => {
  await withStubbedFetch(
    () => jsonResponse(fullDocument()),
    async (calls) => {
      const detach = attachPinGate();
      try {
        confirmPin("1234", currentPinSession());
        startPinSession();
        const pending = getSettings("1234");
        await sleep(0);
        assert.equal(calls.length, 0);
        confirmPin("1234", currentPinSession());
        await pending;
        assert.equal(calls.length, 1);
      } finally {
        detach();
      }
    },
  );
});

test("a rejected PIN fails requests locally without calling fetch", async () => {
  await withStubbedFetch(
    () => jsonResponse(fullDocument()),
    async (calls) => {
      const detach = attachPinGate();
      try {
        markPinRejected("1234");
        await assert.rejects(getSettings("1234"), isUnauthorized);
        assert.equal(calls.length, 0);
      } finally {
        detach();
      }
    },
  );
});

test("a bad PIN with concurrent requests sends exactly one fetch", async () => {
  await withStubbedFetch(
    () =>
      new Response(
        JSON.stringify({ code: "unauthenticated", message: "bad" }),
        {
          status: 401,
          headers: { "content-type": "application/json" },
        },
      ),
    async (calls) => {
      const detach = attachPinGate();
      try {
        const outcomes = await Promise.allSettled([
          checkPin("000000"),
          getSettings("000000"),
          checkPin("000000"),
        ]);
        assert.equal(calls.length, 1);
        assert.ok(
          outcomes.every(
            (outcome) =>
              outcome.status === "rejected" && isUnauthorized(outcome.reason),
          ),
        );
      } finally {
        detach();
      }
    },
  );
});

test("two concurrent checkPin calls for one PIN and session send one fetch", async () => {
  await withStubbedFetch(
    () => jsonResponse({}),
    async (calls) => {
      const detach = attachPinGate();
      try {
        await Promise.all([checkPin("123456"), checkPin("123456")]);
        await checkPin("123456");
        assert.equal(calls.length, 1);
      } finally {
        detach();
      }
    },
  );
});
