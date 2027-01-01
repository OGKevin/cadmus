import assert from "node:assert/strict";
import test from "node:test";
import {
  cancelDictionaryUpload,
  deriveUploadName,
  encodeBase64,
  finishDictionaryUpload,
  parseUploadFinish,
  parseUploadStart,
  sendDictionaryUploadPart,
  sendPartBody,
  startDictionaryUpload,
  startUploadBody,
  totalUploadBytes,
  uploadParts,
  validateUploadFiles,
} from "./companion-dictionary-uploads.ts";

const MiB = 1024 * 1024;

test("validateUploadFiles accepts one zip or one dictionary with its index", () => {
  assert.deepEqual(validateUploadFiles([{ name: "A.ZIP", sizeBytes: 1 }]), []);
  assert.deepEqual(
    validateUploadFiles([
      { name: "Spanish.DICT.DZ", sizeBytes: 10 },
      { name: "Spanish.INDEX", sizeBytes: 2 },
    ]),
    [],
  );
  assert.deepEqual(
    validateUploadFiles([
      { name: "word.dict", sizeBytes: 10 },
      { name: "word.index", sizeBytes: 2 },
    ]),
    [],
  );
  assert.deepEqual(validateUploadFiles([]), []);
});

test("validateUploadFiles names unsupported files", () => {
  assert.deepEqual(validateUploadFiles([{ name: "X.TXT", sizeBytes: 1 }]), [
    { kind: "unsupported", names: ["X.TXT"] },
  ]);
  assert.deepEqual(
    validateUploadFiles([{ name: "a.dict.dz.exe", sizeBytes: 1 }]),
    [{ kind: "unsupported", names: ["a.dict.dz.exe"] }],
  );
  assert.deepEqual(
    validateUploadFiles([
      { name: "ok.zip", sizeBytes: 10 },
      { name: "notes.txt", sizeBytes: 2 },
    ]),
    [{ kind: "unsupported", names: ["notes.txt"] }, { kind: "zipWithOthers" }],
  );
});

test("validateUploadFiles reports zip and pair rules", () => {
  assert.deepEqual(
    validateUploadFiles([
      { name: "one.zip", sizeBytes: 10 },
      { name: "two.zip", sizeBytes: 10 },
    ]),
    [{ kind: "zipWithOthers" }, { kind: "zipCount" }],
  );
  assert.deepEqual(
    validateUploadFiles([{ name: "spanish.dict.dz", sizeBytes: 10 }]),
    [{ kind: "missingIndex" }],
  );
  assert.deepEqual(
    validateUploadFiles([{ name: "spanish.index", sizeBytes: 10 }]),
    [{ kind: "missingDictionary" }],
  );
  assert.deepEqual(
    validateUploadFiles([
      { name: "a.dict", sizeBytes: 10 },
      { name: "b.dict.dz", sizeBytes: 10 },
    ]),
    [{ kind: "missingIndex" }, { kind: "dictionaryCount" }],
  );
  assert.deepEqual(
    validateUploadFiles([
      { name: "a.dict", sizeBytes: 10 },
      { name: "a.index", sizeBytes: 2 },
      { name: "b.index", sizeBytes: 2 },
    ]),
    [{ kind: "indexCount" }],
  );
  assert.deepEqual(
    validateUploadFiles([
      { name: "a.dict", sizeBytes: 10 },
      { name: "b.index", sizeBytes: 2 },
    ]),
    [{ kind: "indexMismatch", expected: "a.index" }],
  );
});

test("deriveUploadName and totalUploadBytes read selected files", () => {
  assert.equal(
    deriveUploadName([{ name: "my-dictionary.dict.dz", sizeBytes: 1 }]),
    "My dictionary",
  );
  assert.equal(
    deriveUploadName([{ name: "spanish_index.zip", sizeBytes: 1 }]),
    "Spanish index",
  );
  assert.equal(deriveUploadName([{ name: "notes.txt", sizeBytes: 1 }]), "");
  assert.equal(
    totalUploadBytes([
      { name: "a.dict", sizeBytes: 10 },
      { name: "a.index", sizeBytes: 5 },
    ]),
    15,
  );
});

test("uploadParts splits by maxPartBytes", () => {
  assert.deepEqual(uploadParts(0, MiB), []);
  assert.deepEqual(uploadParts(2 * MiB, MiB), [
    { offset: 0, length: MiB },
    { offset: MiB, length: MiB },
  ]);
  assert.deepEqual(uploadParts(2 * MiB + 5, MiB), [
    { offset: 0, length: MiB },
    { offset: MiB, length: MiB },
    { offset: 2 * MiB, length: 5 },
  ]);
  assert.deepEqual(uploadParts(7, 10), [{ offset: 0, length: 7 }]);
  assert.throws(() => uploadParts(1, 0), /positive integer/);
  assert.throws(() => uploadParts(-1, 10), /non-negative integer/);
});

test("encodeBase64 encodes bytes", () => {
  assert.equal(encodeBase64(new Uint8Array()), "");
  assert.equal(encodeBase64(new Uint8Array([104, 105])), "aGk=");
  const large = new Uint8Array(100_000).fill(65);
  assert.equal(encodeBase64(large).length, Math.ceil(100_000 / 3) * 4);
});

test("request bodies follow Connect JSON conventions", () => {
  assert.deepEqual(
    startUploadBody({
      name: "Spanish",
      language: "es",
      files: [
        { name: "spanish.dict.dz", sizeBytes: 10 },
        { name: "spanish.index", sizeBytes: 0 },
      ],
    }),
    {
      name: "Spanish",
      language: "es",
      files: [
        { name: "spanish.dict.dz", sizeBytes: "10" },
        { name: "spanish.index" },
      ],
    },
  );
  assert.deepEqual(
    startUploadBody({
      name: "Spanish",
      language: "",
      files: [{ name: "spanish.zip", sizeBytes: 0 }],
    }),
    { name: "Spanish", files: [{ name: "spanish.zip" }] },
  );
  assert.deepEqual(
    sendPartBody({
      upload: "u1",
      file: 0,
      offset: 0,
      data: new Uint8Array([104, 105]),
    }),
    {
      upload: "u1",
      data: "aGk=",
    },
  );
  assert.deepEqual(
    sendPartBody({
      upload: "u1",
      file: 1,
      offset: 2 * MiB,
      data: new Uint8Array(0),
    }),
    {
      upload: "u1",
      file: 1,
      offset: String(2 * MiB),
    },
  );
});

test("parseUploadStart reads ids, part size and refusals", () => {
  assert.deepEqual(
    parseUploadStart({
      upload: "upload-1",
      maxPartBytes: MiB,
      refusal: "UPLOAD_REFUSAL_UNSPECIFIED",
    }),
    { refusal: "unspecified", upload: "upload-1", maxPartBytes: MiB },
  );
  assert.deepEqual(parseUploadStart({ refusal: "UPLOAD_REFUSAL_NAME_TAKEN" }), {
    refusal: "nameTaken",
    upload: "",
    maxPartBytes: 0,
  });
  assert.deepEqual(parseUploadStart({}), {
    refusal: null,
    upload: "",
    maxPartBytes: 0,
  });
  assert.equal(
    parseUploadStart({ refusal: "UPLOAD_REFUSAL_FUTURE" }).refusal,
    "unspecified",
  );
  assert.equal(
    parseUploadStart({ refusal: "UPLOAD_REFUSAL_INSUFFICIENT_SPACE" }).refusal,
    "insufficientSpace",
  );
  assert.throws(() => parseUploadStart([]), /is not an object/);
  assert.throws(
    () => parseUploadStart({ refusal: 7 }),
    /expected an enum name/,
  );
  assert.throws(
    () => parseUploadStart({ maxPartBytes: "many" }),
    /expected an unsigned integer/,
  );
  assert.throws(
    () => parseUploadStart({ maxPartBytes: "4294967296" }),
    /expected a uint32/,
  );
});

test("parseUploadFinish reads dictionary id and refusals", () => {
  assert.deepEqual(parseUploadFinish({ dictionary: "manual-spanish" }), {
    refusal: null,
    dictionary: "manual-spanish",
  });
  assert.deepEqual(
    parseUploadFinish({ refusal: "UPLOAD_REFUSAL_UNREADABLE" }),
    { refusal: "unreadable", dictionary: "" },
  );
  assert.deepEqual(parseUploadFinish({ refusal: "UPLOAD_REFUSAL_STORAGE" }), {
    refusal: "storage",
    dictionary: "",
  });
  assert.equal(
    parseUploadFinish({ refusal: "UPLOAD_REFUSAL_UNKNOWN" }).refusal,
    "unspecified",
  );
  assert.throws(() => parseUploadFinish(null), /is not an object/);
  assert.throws(
    () => parseUploadFinish({ dictionary: 5 }),
    /expected a string/,
  );
});

test("upload calls use the DictionaryUploads procedures and payloads", async () => {
  const calls: Array<{ url: unknown; init: RequestInit }> = [];
  const original = globalThis.fetch;
  globalThis.fetch = (async (input: unknown, init?: RequestInit) => {
    calls.push({ url: input, init: init ?? {} });
    const url = String(input);
    if (url.endsWith("/Start")) {
      return new Response(
        JSON.stringify({ upload: "u1", maxPartBytes: 1024 }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    }
    if (url.endsWith("/Finish")) {
      return new Response(JSON.stringify({ dictionary: "manual-spanish" }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    return new Response("{}", {
      status: 200,
      headers: { "content-type": "application/json" },
    });
  }) as typeof fetch;
  try {
    const controller = new AbortController();
    const started = await startDictionaryUpload(
      "123456",
      {
        name: "Spanish",
        language: "es",
        files: [{ name: "spanish.dict.dz", sizeBytes: 8 }],
      },
      controller.signal,
    );
    assert.deepEqual(started, {
      refusal: null,
      upload: "u1",
      maxPartBytes: 1024,
    });
    await sendDictionaryUploadPart(
      "123456",
      {
        upload: "u1",
        file: 0,
        offset: 0,
        data: new Uint8Array([104, 105]),
      },
      controller.signal,
    );
    const finished = await finishDictionaryUpload(
      "123456",
      "u1",
      controller.signal,
    );
    assert.deepEqual(finished, {
      refusal: null,
      dictionary: "manual-spanish",
    });
    await cancelDictionaryUpload("123456", "u1");
    assert.deepEqual(
      calls.map((call) => call.url),
      [
        "/cadmus.api.public.v1.DictionaryUploads/Start",
        "/cadmus.api.public.v1.DictionaryUploads/SendPart",
        "/cadmus.api.public.v1.DictionaryUploads/Finish",
        "/cadmus.api.public.v1.DictionaryUploads/Cancel",
      ],
    );
    assert.deepEqual(JSON.parse(String(calls[0]?.init.body)), {
      name: "Spanish",
      language: "es",
      files: [{ name: "spanish.dict.dz", sizeBytes: "8" }],
    });
    assert.deepEqual(JSON.parse(String(calls[1]?.init.body)), {
      upload: "u1",
      data: "aGk=",
    });
    assert.deepEqual(JSON.parse(String(calls[2]?.init.body)), {
      upload: "u1",
    });
    assert.deepEqual(JSON.parse(String(calls[3]?.init.body)), {
      upload: "u1",
    });
    assert.equal(calls[0]?.init.signal, controller.signal);
    assert.equal(calls[1]?.init.signal, controller.signal);
    assert.equal(calls[2]?.init.signal, controller.signal);
    assert.equal(calls[0]?.init.headers?.["Authorization"], "Bearer 123456");
  } finally {
    globalThis.fetch = original;
  }
});
