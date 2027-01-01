import assert from "node:assert/strict";
import test from "node:test";
import { classifyCompanionFailure } from "./companion.ts";
import {
  lookUp,
  parseDictionaryEntry,
  parseDictionaryMatches,
  parseLookUpResponse,
  parseSuggestResponse,
  suggest,
  type LookupProblem,
} from "./companion-dictionary-lookup.ts";
import {
  isCacheableLookUp,
  lookUpCacheSignature,
  lookupCacheKey,
  LookUpCache,
} from "../components/companion-dictionaries/lookup/cache.ts";
import {
  buildDefinitionTree,
  buildPlainDefinition,
  sanitizeDefinitionSource,
  sensesFromDefinitionSource,
  sensesFromPlainText,
  splitDefinitionWords,
  type DefinitionNode,
  type DefinitionSourceNode,
} from "../components/companion-dictionaries/lookup/tree.ts";

test("parseDictionaryEntry reads fields and rejects bad shapes", () => {
  assert.deepEqual(
    parseDictionaryEntry({ headword: "running", body: "<p>Move fast.</p>" }),
    { headword: "running", body: "<p>Move fast.</p>" },
  );
  assert.deepEqual(parseDictionaryEntry({}), { headword: "", body: "" });
  assert.throws(() => parseDictionaryEntry(null), /is not an object/);
  assert.throws(
    () => parseDictionaryEntry({ headword: 3 }),
    /expected a string/,
  );
  assert.throws(() => parseDictionaryEntry({ body: [] }), /expected a string/);
});

test("parseDictionaryMatches reads entries and problems", () => {
  const parsed = parseDictionaryMatches({
    dictionary: "reader-en",
    entries: [{ headword: "run", body: "move" }],
    problem: "LOOKUP_PROBLEM_INDEXING",
  });
  assert.deepEqual(parsed, {
    dictionary: "reader-en",
    entries: [{ headword: "run", body: "move" }],
    problem: "indexing",
    truncated: false,
  });
  assert.deepEqual(parseDictionaryMatches({}), {
    dictionary: "",
    entries: [],
    problem: "unspecified",
    truncated: false,
  });
  assert.equal(parseDictionaryMatches({ truncated: true }).truncated, true);
  assert.equal(
    parseDictionaryMatches({ problem: "LOOKUP_PROBLEM_UNREADABLE" }).problem,
    "unreadable",
  );
  assert.equal(
    parseDictionaryMatches({ problem: "LOOKUP_PROBLEM_FUTURE" }).problem,
    "unspecified",
  );
  assert.throws(
    () => parseDictionaryMatches({ entries: {} }),
    /expected a list/,
  );
  assert.throws(
    () => parseDictionaryMatches({ entries: [3] }),
    /is not an object/,
  );
  assert.throws(
    () => parseDictionaryMatches({ problem: 1 }),
    /expected an enum name/,
  );
});

test("parseLookUpResponse reads dictionaries and similar spellings", () => {
  const parsed = parseLookUpResponse({
    dictionaries: [
      {
        dictionary: "reader-en",
        entries: [{ headword: "running", body: "<p>Noun</p>" }],
      },
    ],
    similar: ["run", "runner"],
  });
  assert.deepEqual(parsed, {
    dictionaries: [
      {
        dictionary: "reader-en",
        entries: [{ headword: "running", body: "<p>Noun</p>" }],
        problem: "unspecified",
        truncated: false,
      },
    ],
    similar: ["run", "runner"],
  });
  assert.deepEqual(parseLookUpResponse({}), { dictionaries: [], similar: [] });
  assert.throws(
    () => parseLookUpResponse({ dictionaries: "none" }),
    /expected a list/,
  );
  assert.throws(
    () => parseLookUpResponse({ similar: [1] }),
    /lookup response\.similar.*expected a string/,
  );
});

test("parseSuggestResponse reads words and defaults", () => {
  assert.deepEqual(parseSuggestResponse({ words: ["run", "running"] }), {
    words: ["run", "running"],
  });
  assert.deepEqual(parseSuggestResponse({}), { words: [] });
  assert.throws(
    () => parseSuggestResponse({ words: ["run", 2] }),
    /suggest response\.words.*expected a string/,
  );
  assert.throws(
    () => parseSuggestResponse({ words: "run" }),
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

test("lookup calls use Connect JSON and pass the abort signal", async () => {
  await withStubbedFetch(
    (url) => {
      if (url.endsWith("/Suggest")) return jsonResponse({ words: ["run"] });
      return jsonResponse({
        dictionaries: [{ dictionary: "reader-en", entries: [] }],
        similar: ["run"],
      });
    },
    async (calls) => {
      const controller = new AbortController();
      const found = await lookUp("123456", "running");
      assert.deepEqual(found.similar, ["run"]);
      await lookUp("123456", "running", "reader-fr");
      assert.deepEqual(await suggest("123456", "ru"), ["run"]);
      await suggest("123456", "ru", "reader-fr", controller.signal);
      assert.deepEqual(
        calls.map((call) => call.url),
        [
          "/cadmus.api.public.v1.DictionaryLookup/LookUp",
          "/cadmus.api.public.v1.DictionaryLookup/LookUp",
          "/cadmus.api.public.v1.DictionaryLookup/Suggest",
          "/cadmus.api.public.v1.DictionaryLookup/Suggest",
        ],
      );
      assert.deepEqual(requestBody(calls[0]), { word: "running" });
      assert.deepEqual(requestBody(calls[1]), {
        word: "running",
        dictionary: "reader-fr",
      });
      assert.deepEqual(requestBody(calls[2]), { prefix: "ru" });
      assert.deepEqual(requestBody(calls[3]), {
        prefix: "ru",
        dictionary: "reader-fr",
      });
      assert.equal(calls[0]?.init.headers?.["Authorization"], "Bearer 123456");
      assert.equal(calls[0]?.init.headers?.["Connect-Protocol-Version"], "1");
      assert.equal(calls[3]?.init.signal, controller.signal);
    },
  );
});

test("lookup requests keep Connect errors", async () => {
  await withStubbedFetch(
    () =>
      new Response(
        JSON.stringify({ code: "not_found", message: "no such dictionary" }),
        { status: 404, headers: { "content-type": "application/json" } },
      ),
    async () => {
      await assert.rejects(lookUp("123456", "running", "missing"), (error) => {
        assert.equal(classifyCompanionFailure(error).kind, "visible");
        assert.equal((error as Error).message, "no such dictionary");
        return true;
      });
    },
  );
});

function textNode(text: string): DefinitionSourceNode {
  return { type: "text", text };
}

function elementNode(
  tag: string,
  children: DefinitionSourceNode[] = [],
  attributes?: Record<string, string>,
): DefinitionSourceNode {
  return { type: "element", tag, attributes, children };
}

function collectNodes(
  nodes: DefinitionNode[],
  visit: (node: DefinitionNode) => void,
) {
  for (const node of nodes) {
    visit(node);
    if (node.kind === "element") collectNodes(node.children, visit);
  }
}

function textOfNodes(nodes: DefinitionNode[]): string {
  return nodes
    .map((node) => {
      if (node.kind === "text") return node.text;
      if (node.kind === "word") return node.word;
      if (node.kind === "placeholder") return "";
      return textOfNodes(node.children);
    })
    .join("");
}

test("top-level inline text is grouped into one paragraph", () => {
  const source: DefinitionSourceNode[] = [
    textNode("knab + o\n"),
    elementNode("p", [elementNode("b", [textNode("Signifo")])]),
    textNode("\n"),
    elementNode("ol", [elementNode("li", [textNode("Virseksa infano.")])]),
  ];
  const tree = buildDefinitionTree(source);
  assert.equal(tree.length, 3);
  const first = tree[0];
  assert.equal(first?.kind, "element");
  if (!first || first.kind !== "element") return;
  assert.equal(first.tag, "p");
  assert.equal(textOfNodes(first.children), "knab + o\n");
  const words: string[] = [];
  collectNodes(first.children, (node) => {
    if (node.kind === "word") words.push(node.word);
  });
  assert.deepEqual(words, ["knab", "o"]);
  const second = tree[1];
  assert.equal(second?.kind, "element");
  if (!second || second.kind !== "element") return;
  assert.equal(second.tag, "p");
  const third = tree[2];
  assert.equal(third?.kind, "element");
  if (!third || third.kind !== "element") return;
  assert.equal(third.tag, "ol");
});

test("reader dictionary nested lists move into the item before them", () => {
  const source: DefinitionSourceNode[] = [
    elementNode("p", [elementNode("b", [textNode("Noun")])]),
    elementNode("ol", [
      elementNode("li", [
        elementNode("i", [textNode("sports")]),
        textNode(" The act of moving quickly over a course."),
      ]),
      elementNode(
        "ol",
        [
          elementNode("li", [
            elementNode("dd", [textNode("Synonyms: jogging, racing")]),
          ]),
        ],
        { style: "list-style-type: lower-alpha" },
      ),
    ]),
  ];
  const safe = sanitizeDefinitionSource(source);
  assert.equal(safe.length, 2);
  const list = safe[1];
  assert.equal(list?.kind, "element");
  if (!list || list.kind !== "element") return;
  assert.equal(list.tag, "ol");
  assert.equal(list.listStyleType, undefined);
  assert.equal(list.children.length, 1);
  const item = list.children[0];
  assert.equal(item?.kind, "element");
  if (!item || item.kind !== "element") return;
  assert.equal(item.tag, "li");
  assert.equal(item.children.length, 3);
  const nested = item.children[2];
  assert.equal(nested?.kind, "element");
  if (!nested || nested.kind !== "element") return;
  assert.equal(nested.tag, "ol");
  assert.equal(nested.listStyleType, "lower-alpha");
  const tree = buildDefinitionTree(source);
  const words: string[] = [];
  collectNodes(tree, (node) => {
    if (node.kind === "word") words.push(node.word);
  });
  assert.deepEqual(words.slice(0, 6), [
    "Noun",
    "sports",
    "The",
    "act",
    "of",
    "moving",
  ]);
});

test("drawings become a placeholder and unknown tags unwrap", () => {
  const source: DefinitionSourceNode[] = [
    elementNode(
      "p",
      [
        textNode("Before "),
        elementNode("svg", [elementNode("path", [], { d: "M0 0 L10 10" })], {
          viewBox: "0 0 10 10",
          onload: "alert(1)",
        }),
        textNode(" after "),
        elementNode("img", [], {
          src: "https://example.com/track.png",
          alt: "tracker",
        }),
        textNode(" end "),
        elementNode("masc", [textNode("noun")]),
      ],
      { onclick: "alert(1)" },
    ),
  ];
  const safe = sanitizeDefinitionSource(source);
  const placeholders: DefinitionNode[] = [];
  const tags: string[] = [];
  collectNodes(safe, (node) => {
    if (node.kind === "placeholder") placeholders.push(node);
    if (node.kind === "element") tags.push(node.tag);
  });
  assert.equal(placeholders.length, 2);
  assert.deepEqual(tags, ["p"]);
  assert.equal(textOfNodes(safe), "Before  after  end noun");
  assert.equal(JSON.stringify(safe).includes("example.com"), false);
  assert.equal(JSON.stringify(safe).includes("alert"), false);
  assert.equal(JSON.stringify(safe).includes("svg"), false);
});

test("hostile markup drops content and copies no attributes", () => {
  const source: DefinitionSourceNode[] = [
    elementNode("p", [
      textNode("Safe text before"),
      elementNode("script", [textNode("window.__pwned = true")]),
      elementNode("style", [textNode("body { display: none }")]),
      textNode(" and after."),
    ]),
    elementNode(
      "p",
      [
        elementNode("b", [textNode("Bold")]),
        textNode(" with "),
        elementNode("a", [textNode("a bad link")], {
          href: "javascript:window.__pwned = true",
        }),
        textNode(", "),
        elementNode("img", [], {
          src: "https://example.com/tracker.png",
          alt: "remote",
        }),
        textNode(" and "),
        elementNode("span", [textNode("styled span")], {
          style: "color:red;position:fixed",
          onclick: "window.__pwned = true",
        }),
        textNode("."),
      ],
      { onclick: "window.__pwned = true" },
    ),
    elementNode("p", [
      textNode("Reference: "),
      elementNode("button", [textNode("button text")], {
        onclick: "alert(1)",
      }),
    ]),
  ];
  const allowed = new Set([
    "p",
    "b",
    "strong",
    "i",
    "em",
    "u",
    "s",
    "ol",
    "ul",
    "li",
    "dl",
    "dt",
    "dd",
    "sub",
    "sup",
    "small",
    "big",
    "code",
    "br",
    "span",
  ]);
  const safe = sanitizeDefinitionSource(source);
  let placeholderCount = 0;
  collectNodes(safe, (node) => {
    if (node.kind === "placeholder") placeholderCount += 1;
    if (node.kind !== "element") return;
    assert.equal(allowed.has(node.tag), true, `unlisted tag ${node.tag}`);
    assert.deepEqual(
      Object.keys(node).sort(),
      ["children", "kind", "tag"].concat(node.unstyled ? ["unstyled"] : []),
    );
  });
  assert.equal(placeholderCount, 1);
  const text = textOfNodes(safe);
  assert.match(text, /Safe text before and after\./);
  assert.match(text, /a bad link/);
  assert.match(text, /styled span/);
  assert.match(text, /button text/);
  const serialized = JSON.stringify(safe);
  assert.equal(serialized.includes("__pwned"), false);
  assert.equal(serialized.includes("display: none"), false);
  assert.equal(serialized.includes("javascript:"), false);
  assert.equal(serialized.includes("tracker.png"), false);
  assert.equal(serialized.includes("onclick"), false);
  assert.equal(serialized.includes("color:red"), false);
});

test("only checked list style types are kept", () => {
  const allowed = sanitizeDefinitionSource([
    elementNode("ol", [elementNode("li", [textNode("one")])], {
      style: "list-style-type: lower-alpha",
    }),
    elementNode("ul", [elementNode("li", [textNode("two")])], {
      style: "list-style-type: url(x.png)",
    }),
    elementNode("ol", [elementNode("li", [textNode("three")])], {
      style: "list-style-type: upper-roman; color: red",
    }),
    elementNode("span", [textNode("four")], {
      style: "list-style-type: circle",
    }),
  ]);
  const lists = allowed.filter(
    (node): node is Extract<DefinitionNode, { kind: "element" }> =>
      node.kind === "element",
  );
  assert.equal(lists[0]?.listStyleType, "lower-alpha");
  assert.equal(lists[1]?.listStyleType, undefined);
  assert.equal(lists[2]?.listStyleType, "upper-roman");
  assert.equal(lists[3]?.listStyleType, undefined);
  assert.equal(JSON.stringify(lists[3]).includes("circle"), false);
});

test("unmarked text keeps its line breaks and words", () => {
  const body = "First line\nSecond line, with words.\n\nLast <word> line";
  const nodes = buildPlainDefinition(body);
  assert.equal(
    nodes.some((node) => node.kind === "element"),
    false,
  );
  assert.equal(textOfNodes(nodes), body);
  const words: string[] = [];
  collectNodes(nodes, (node) => {
    if (node.kind === "word") words.push(node.word);
  });
  assert.deepEqual(words, [
    "First",
    "line",
    "Second",
    "line",
    "with",
    "words",
    "Last",
    "word",
    "line",
  ]);
});

test("words are split with indexes and keep punctuation", () => {
  const nodes = splitDefinitionWords([
    { kind: "text", text: "A runner runs, daily. don't well-known" },
  ]);
  const words: string[] = [];
  collectNodes(nodes, (node) => {
    if (node.kind === "word") words.push(`${node.index}:${node.word}`);
  });
  assert.deepEqual(words, [
    "0:A",
    "1:runner",
    "2:runs",
    "3:daily",
    "4:don't",
    "5:well-known",
  ]);
  assert.equal(textOfNodes(nodes), "A runner runs, daily. don't well-known");
});

test("long text runs split into words without overflowing", () => {
  const text = "word ".repeat(100_000).trim();
  const nodes = splitDefinitionWords([{ kind: "text", text }]);
  const words: DefinitionNode[] = [];
  collectNodes(nodes, (node) => {
    if (node.kind === "word") words.push(node);
  });
  assert.equal(words.length, 100_000);
  const last = words[words.length - 1];
  assert.equal(last?.kind, "word");
  if (last?.kind === "word") {
    assert.equal(last.word, "word");
    assert.equal(last.index, 99_999);
  }
});

test("preview senses come from list items, paragraphs or plain lines", () => {
  const source: DefinitionSourceNode[] = [
    elementNode("p", [textNode("Noun")]),
    elementNode("ol", [
      elementNode("li", [textNode("First sense")]),
      elementNode("li", [textNode("Second sense, with detail")]),
      elementNode("li", [textNode("Third sense")]),
    ]),
  ];
  assert.deepEqual(sensesFromDefinitionSource(source), [
    "First sense",
    "Second sense, with detail",
  ]);
  assert.deepEqual(
    sensesFromDefinitionSource([
      elementNode("p", [textNode("One paragraph")]),
      elementNode("p", [textNode("Two paragraph")]),
    ]),
    ["One paragraph", "Two paragraph"],
  );
  assert.deepEqual(
    sensesFromDefinitionSource([
      elementNode("p", [
        textNode("Before "),
        elementNode("svg", []),
        textNode(" after"),
      ]),
    ]),
    ["Before after"],
  );
  assert.deepEqual(sensesFromPlainText("first line\n\nsecond line\nthird"), [
    "first line",
    "second line",
  ]);
});

test("cache keys keep the trimmed word's case", () => {
  assert.equal(lookupCacheKey("  Polish \n"), "Polish");
  const cache = new LookUpCache(10);
  cache.sync("one");
  cache.set("one", "Polish", { dictionaries: [], similar: ["Polish"] });
  cache.set("one", "polish", { dictionaries: [], similar: ["polish"] });
  assert.deepEqual(cache.get(" Polish ")?.similar, ["Polish"]);
  assert.deepEqual(cache.get("polish")?.similar, ["polish"]);
});

test("cache never stores answers with problems", () => {
  const cache = new LookUpCache(10);
  cache.sync("one");
  const problem = {
    dictionaries: [
      {
        dictionary: "reader-en",
        entries: [],
        problem: "indexing" as const,
        truncated: false,
      },
    ],
    similar: [],
  };
  assert.equal(isCacheableLookUp(problem), false);
  cache.set("one", "running", problem);
  assert.equal(cache.get("running"), undefined);
  assert.equal(cache.size, 0);
});

test("cache drops entries when dictionaries or versions change", () => {
  const first = lookUpCacheSignature([
    { id: "reader-en", version: "1", indexing: null },
    { id: "reader-fr", version: "1", indexing: null },
  ]);
  const reordered = lookUpCacheSignature([
    { id: "reader-fr", version: "1", indexing: null },
    { id: "reader-en", version: "1", indexing: null },
  ]);
  assert.equal(first, reordered);
  assert.notEqual(
    first,
    lookUpCacheSignature([
      { id: "reader-en", version: "2", indexing: null },
      { id: "reader-fr", version: "1", indexing: null },
    ]),
  );
  assert.notEqual(
    first,
    lookUpCacheSignature([
      { id: "reader-en", version: "1", indexing: { indexed: 1, total: 2 } },
      { id: "reader-fr", version: "1", indexing: null },
    ]),
  );
  const cache = new LookUpCache(10);
  cache.sync(first);
  cache.set(first, "running", { dictionaries: [], similar: [] });
  assert.ok(cache.get("running"));
  cache.sync(reordered);
  assert.ok(cache.get("running"));
  cache.sync(
    lookUpCacheSignature([
      { id: "reader-en", version: "1", indexing: { indexed: 1, total: 2 } },
      { id: "reader-fr", version: "1", indexing: null },
    ]),
  );
  assert.equal(cache.get("running"), undefined);
});

test("cache skips an answer that started under an old signature", () => {
  const cache = new LookUpCache(10);
  cache.sync("new");
  cache.set("old", "running", { dictionaries: [], similar: [] });
  assert.equal(cache.get("running"), undefined);
  assert.equal(cache.size, 0);
  cache.set("new", "running", { dictionaries: [], similar: [] });
  assert.ok(cache.get("running"));
});

test("lookup problem enum values map to their names", () => {
  const values: LookupProblem[] = ["unspecified", "indexing", "unreadable"];
  assert.deepEqual(
    values.map(
      (value) =>
        parseDictionaryMatches({
          problem:
            value === "indexing"
              ? "LOOKUP_PROBLEM_INDEXING"
              : value === "unreadable"
                ? "LOOKUP_PROBLEM_UNREADABLE"
                : "LOOKUP_PROBLEM_UNSPECIFIED",
        }).problem,
    ),
    values,
  );
});
