import assert from "node:assert/strict";
import test from "node:test";
import {
  createDeviceMenuCheck,
  createOneShotDeviceCheck,
} from "./device-menu.ts";

type FetchCall = { url: unknown; init: RequestInit };

function deviceResponse(): Response {
  return new Response(
    JSON.stringify({
      version: { major: 0, minor: 12, patch: 0 },
      hostname: "kobo",
      locale: "LOCALE_EN_US",
    }),
    {
      status: 200,
      headers: { "content-type": "application/json" },
    },
  );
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

function memoryStorage(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  const storage = {
    get length() {
      return data.size;
    },
    clear: () => data.clear(),
    getItem: (key: string) => data.get(key) ?? null,
    key: (index: number) => [...data.keys()][index] ?? null,
    removeItem: (key: string) => {
      data.delete(key);
    },
    setItem: (key: string, value: string) => {
      data.set(key, value);
    },
  } as Storage;
  return { storage, data };
}

async function withSessionStorage(
  storage: Storage | (() => Storage),
  run: () => Promise<void>,
): Promise<void> {
  const descriptor = Object.getOwnPropertyDescriptor(
    globalThis,
    "sessionStorage",
  );
  Object.defineProperty(globalThis, "sessionStorage", {
    configurable: true,
    get: () => (typeof storage === "function" ? storage() : storage),
  });
  try {
    await run();
  } finally {
    if (descriptor) {
      Object.defineProperty(globalThis, "sessionStorage", descriptor);
    } else {
      Reflect.deleteProperty(globalThis, "sessionStorage");
    }
  }
}

function neverAnswer(init: RequestInit): Promise<Response> {
  return new Promise<Response>((_, reject) => {
    const signal = init.signal;
    const abort = () => reject(new DOMException("Aborted", "AbortError"));
    if (signal?.aborted) abort();
    else signal?.addEventListener("abort", abort, { once: true });
  });
}

test("a kept yes or no is served from storage without a request on a new page load", async () => {
  const cases: [() => Response, boolean, string][] = [
    [deviceResponse, true, "1"],
    [() => new Response("", { status: 404 }), false, "0"],
  ];
  for (const [respond, expected, stored] of cases) {
    const { storage, data } = memoryStorage();
    await withSessionStorage(storage, async () => {
      await withStubbedFetch(respond, async () => {
        assert.equal(await createDeviceMenuCheck(50)(), expected);
      });
      assert.equal(data.get("cadmus.servedByDevice"), stored);
      let requested = 0;
      await withStubbedFetch(
        () => {
          requested += 1;
          return deviceResponse();
        },
        async () => {
          assert.equal(await createDeviceMenuCheck(50)(), expected);
        },
      );
      assert.equal(requested, 0);
    });
  }
});

test("a failure or timeout stores nothing and is asked again on a new page load", async () => {
  const failures: ((init: RequestInit) => Response | Promise<Response>)[] = [
    () => {
      throw new TypeError("network error");
    },
    neverAnswer,
  ];
  for (const respond of failures) {
    const { storage, data } = memoryStorage();
    await withSessionStorage(storage, async () => {
      await withStubbedFetch(respond, async (calls) => {
        assert.equal(await createDeviceMenuCheck(20)(), false);
        assert.equal(calls.length, 1);
      });
      assert.equal(data.has("cadmus.servedByDevice"), false);
      await withStubbedFetch(deviceResponse, async (calls) => {
        assert.equal(await createDeviceMenuCheck(20)(), true);
        assert.equal(calls.length, 1);
      });
      assert.equal(data.get("cadmus.servedByDevice"), "1");
    });
  }
});

test("throwing storage still gives the live answer", async () => {
  const throwingStorage = {
    length: 0,
    clear: () => undefined,
    key: () => null,
    removeItem: () => undefined,
    getItem: () => {
      throw new Error("blocked");
    },
    setItem: () => {
      throw new Error("blocked");
    },
  } as Storage;
  const sources: (Storage | (() => Storage))[] = [
    throwingStorage,
    () => {
      throw new Error("blocked");
    },
  ];
  for (const storage of sources) {
    await withSessionStorage(storage, async () => {
      await withStubbedFetch(deviceResponse, async (calls) => {
        assert.equal(await createDeviceMenuCheck(50)(), true);
        assert.equal(calls.length, 1);
      });
    });
  }
});

test("two calls in one page load make one request", async () => {
  const { storage } = memoryStorage();
  await withSessionStorage(storage, async () => {
    await withStubbedFetch(deviceResponse, async (calls) => {
      const check = createDeviceMenuCheck(50);
      const [first, second] = await Promise.all([check(), check()]);
      assert.equal(first, true);
      assert.equal(second, true);
      assert.equal(await check(), true);
      assert.equal(calls.length, 1);
    });
  });
});

test("an injected check never touches storage", async () => {
  let reads = 0;
  let writes = 0;
  const storage = {
    length: 0,
    clear: () => undefined,
    key: () => null,
    removeItem: () => undefined,
    getItem: () => {
      reads += 1;
      return "1";
    },
    setItem: () => {
      writes += 1;
    },
  } as Storage;
  await withSessionStorage(storage, async () => {
    let checks = 0;
    const check = createOneShotDeviceCheck(async () => {
      checks += 1;
      return false;
    });
    assert.equal(await check(), false);
    assert.equal(await check(), false);
    assert.equal(checks, 1);
  });
  assert.equal(reads, 0);
  assert.equal(writes, 0);
});
