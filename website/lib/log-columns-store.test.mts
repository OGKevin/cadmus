import assert from "node:assert/strict";
import test from "node:test";
import {
  LOG_COLUMNS_KEY as STORAGE_KEY,
  createLogColumnsStore,
} from "./log-columns-store.ts";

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

function stubWindow(window: unknown): () => void {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    writable: true,
    value: window,
  });
  return () => {
    if (previous) {
      Object.defineProperty(globalThis, "window", previous);
    } else {
      Reflect.deleteProperty(globalThis, "window");
    }
  };
}

function loadedColumns(stored: string): string[] {
  const { storage } = memoryStorage({ [STORAGE_KEY]: stored });
  const restore = stubWindow({ localStorage: storage });
  try {
    const store = createLogColumnsStore();
    return store.current();
  } finally {
    restore();
  }
}

test("adds columns in order and removes a column", () => {
  const { storage, data } = memoryStorage();
  const restore = stubWindow({ localStorage: storage });
  try {
    const store = createLogColumnsStore();
    store.toggle("path");
    store.toggle("error");
    assert.deepEqual(store.current(), ["path", "error"]);
    store.toggle("path");
    assert.deepEqual(store.current(), ["error"]);
    assert.equal(data.get(STORAGE_KEY), '["error"]');
  } finally {
    restore();
  }
});

test("remembers columns for the next page load", () => {
  const { storage, data } = memoryStorage();
  const restore = stubWindow({ localStorage: storage });
  try {
    const first = createLogColumnsStore();
    first.toggle("path");
    first.toggle("error");
    assert.equal(data.get(STORAGE_KEY), '["path","error"]');
    const second = createLogColumnsStore();
    assert.deepEqual(second.current(), ["path", "error"]);
  } finally {
    restore();
  }
});

test("drops duplicate stored columns", () => {
  assert.deepEqual(loadedColumns('["path","error","path","error"]'), [
    "path",
    "error",
  ]);
});

test("treats garbage and non-string entries as no columns", () => {
  for (const stored of [
    "not json",
    "{}",
    '"path"',
    "null",
    '["path", 1]',
    '["path", null]',
    '["path", ["error"]]',
  ]) {
    assert.deepEqual(loadedColumns(stored), [], stored);
  }
});

test("keeps working in memory when reading storage fails", () => {
  const restore = stubWindow({
    get localStorage(): Storage {
      throw new Error("blocked");
    },
  });
  try {
    const store = createLogColumnsStore();
    assert.deepEqual(store.current(), []);
    store.toggle("path");
    assert.deepEqual(store.current(), ["path"]);
  } finally {
    restore();
  }
});

test("keeps working in memory when writing storage fails", () => {
  const { storage } = memoryStorage({ [STORAGE_KEY]: '["error"]' });
  storage.setItem = () => {
    throw new Error("quota");
  };
  const restore = stubWindow({ localStorage: storage });
  try {
    const store = createLogColumnsStore();
    assert.deepEqual(store.current(), ["error"]);
    store.toggle("path");
    assert.deepEqual(store.current(), ["error", "path"]);
  } finally {
    restore();
  }
});

test("tells subscribers once per change", () => {
  const { storage } = memoryStorage();
  const restore = stubWindow({ localStorage: storage });
  try {
    const store = createLogColumnsStore();
    let calls = 0;
    const unsubscribe = store.subscribe(() => {
      calls += 1;
    });
    store.toggle("path");
    assert.equal(calls, 1);
    store.toggle("error");
    assert.equal(calls, 2);
    store.toggle("path");
    assert.equal(calls, 3);
    unsubscribe();
    store.toggle("error");
    assert.equal(calls, 3);
  } finally {
    restore();
  }
});

test("keeps the snapshot reference between changes", () => {
  const { storage } = memoryStorage();
  const restore = stubWindow({ localStorage: storage });
  try {
    const store = createLogColumnsStore();
    const initial = store.current();
    assert.equal(store.current(), initial);
    store.toggle("path");
    const added = store.current();
    assert.notEqual(added, initial);
    assert.equal(store.current(), added);
  } finally {
    restore();
  }
});
