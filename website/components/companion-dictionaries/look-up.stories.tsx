import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, screen, userEvent, waitFor, within } from "storybook/test";
import type { LookUpResponse } from "@/lib/companion-dictionary-lookup";
import {
  type Args,
  entries,
  AVAILABLE_TAB,
  frenchInstalled,
  overviewWith,
  failed,
  lookupEnglishInstalled,
  lookupInstalled,
  realSwedishInstalled,
  realEsperantoInstalled,
  realEntryBodies,
  lookupResponseFor,
  lookupProblemsResponse,
  lookupSpyApi,
  pageMeta,
  lookupDefinition,
  lookupCallSignals,
  emptyLookupApi,
} from "./story-fixtures";

const meta: Meta<Args> = {
  ...pageMeta,
  title: "Companion/Dictionaries/LookUp",
};

export default meta;
type Story = StoryObj<Args>;

export const LookUp: Story = {
  args: {
    initialTab: "lookup",
    api: lookupSpyApi(),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Look up" });
    const input = await canvas.findByRole("combobox", {
      name: "Search dictionaries",
    });
    await userEvent.type(input, "run");
    await canvas.findByRole("option", { name: "running" });
    await expect(
      canvas.getByRole("option", { name: "run" }),
    ).toBeInTheDocument();
    await userEvent.keyboard("{ArrowDown}");
    await waitFor(() =>
      expect(canvas.getByRole("option", { name: "run" })).toHaveAttribute(
        "aria-selected",
        "true",
      ),
    );
    await userEvent.keyboard("{ArrowDown}");
    await waitFor(() =>
      expect(canvas.getByRole("option", { name: "running" })).toHaveAttribute(
        "aria-selected",
        "true",
      ),
    );
    await userEvent.keyboard("{Enter}");
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    await expect(input).toHaveValue("running");
    await waitFor(() =>
      expect(canvasElement).toHaveTextContent(/personal note with line breaks/),
    );
    await expect(canvas.getByText("Graphic not shown")).toBeVisible();
    expect(
      canvasElement.querySelector('ol[style*="lower-alpha"]'),
    ).not.toBeNull();
    await expect(canvas.getByText("5 installed")).toBeVisible();
    const calls = lookupCallSignals(args.api.lookUp);
    expect(calls.some((call) => call[1] === "running")).toBe(true);
  },
};

export const LookUpEmpty: Story = {
  args: {
    initialTab: "lookup",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Look up" });
    await expect(canvas.getByText("Look a word up")).toBeVisible();
    await expect(
      canvas.getByRole("combobox", { name: "Search dictionaries" }),
    ).toBeVisible();
  },
};

export const OneDictionary: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Look up" });
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const aside = canvas.getByRole("complementary", { name: "Dictionaries" });
    await userEvent.click(
      within(aside).getByRole("button", { name: /^English/ }),
    );
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        1,
      ),
    );
    await expect(
      within(aside).getByRole("button", { name: /^English/ }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(canvasElement).not.toHaveTextContent(
      /personal note with line breaks/,
    );
    expect(
      canvasElement.querySelectorAll(
        '[role="group"][aria-label*="Definition words"]',
      ),
    ).toHaveLength(1);
  },
};

export const LookUpNothingInstalled: Story = {
  args: {
    initialTab: "lookup",
    api: emptyLookupApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("No dictionaries installed");
    await userEvent.click(
      canvas.getByRole("button", { name: "Browse available dictionaries" }),
    );
    await waitFor(() =>
      expect(
        canvas.getByRole("tab", { name: new RegExp(`^${AVAILABLE_TAB}$`) }),
      ).toHaveAttribute("aria-selected", "true"),
    );
    await userEvent.click(canvas.getByRole("tab", { name: "Look up" }));
    await expect(
      await canvas.findByText("No dictionaries installed"),
    ).toBeVisible();
  },
};

export const NoMatch: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "runing",
    initialLookupWord: "runing",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByRole("heading", { name: "No match for “runing”" }),
    ).toBeVisible();
    await expect(canvas.getByText("Near spellings:")).toBeVisible();
    await expect(canvas.getByRole("button", { name: "running" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "run" })).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "running" }));
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const input = canvas.getByRole("combobox", {
      name: "Search dictionaries",
    });
    await userEvent.clear(input);
    await userEvent.type(input, "runing");
    await userEvent.keyboard("{Enter}");
    await expect(
      await canvas.findByRole("heading", { name: "No match for “runing”" }),
    ).toBeVisible();
  },
};

export const LongEntry: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "long",
    initialLookupWord: "long",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const heading = await canvas.findByRole("heading", { name: "long" });
    const article = heading.closest("article");
    if (!article) throw new Error("entry article not found");
    await expect(
      within(article).getByRole("button", { name: "Show more" }),
    ).toBeVisible();
    expect(article.querySelector(".max-h-56")).not.toBeNull();
    await userEvent.click(
      within(article).getByRole("button", { name: "Show more" }),
    );
    await expect(
      within(article).getByRole("button", { name: "Show less" }),
    ).toBeVisible();
    expect(article.querySelector(".max-h-56")).toBeNull();
    await userEvent.click(
      within(article).getByRole("button", { name: "Show less" }),
    );
    await expect(
      within(article).getByRole("button", { name: "Show more" }),
    ).toBeVisible();
    expect(article.querySelector(".max-h-56")).not.toBeNull();
  },
};

export const RealEntries: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "knabo",
    initialLookupWord: "knabo",
    api: lookupSpyApi({
      getOverview: async () =>
        overviewWith([realSwedishInstalled, realEsperantoInstalled]),
      refresh: async () =>
        overviewWith([realSwedishInstalled, realEsperantoInstalled]),
      lookUp: async (_token, word) => {
        const entry = realEntryBodies[word.trim().toLowerCase()];
        return {
          dictionaries: [realSwedishInstalled, realEsperantoInstalled].map(
            (dictionary) => ({
              dictionary: dictionary.id,
              entries:
                entry?.dictionary === dictionary.id
                  ? [{ headword: entry.headword, body: entry.body }]
                  : [],
              problem: "unspecified" as const,
              truncated: false,
            }),
          ),
          similar: [],
        };
      },
      suggest: async () => [],
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("heading", { name: "knabo" });
    const definition = lookupDefinition(canvasElement);
    const first = definition.firstElementChild;
    expect(first?.tagName).toBe("P");
    expect(first).toHaveTextContent("knab + o");
    expect(first?.querySelectorAll("[data-lookup-word]")).toHaveLength(2);
    const input = canvas.getByRole("combobox", {
      name: "Search dictionaries",
    });
    await userEvent.clear(input);
    await userEvent.type(input, "hus");
    await userEvent.keyboard("{Enter}");
    await canvas.findByRole("heading", { name: "hus" });
    const husDefinition = lookupDefinition(canvasElement);
    expect(husDefinition.firstElementChild?.tagName).toBe("P");
    expect(husDefinition.firstElementChild).toHaveTextContent("/hʉːs/");
    const nestedList = husDefinition.querySelector("ol ol");
    expect(nestedList).not.toBeNull();
    expect(nestedList?.getAttribute("style")).toContain("lower-alpha");
    await expect(husDefinition).toHaveTextContent(/Synonymer: beluga/);
    await userEvent.clear(input);
    await userEvent.type(input, "vatten");
    await userEvent.keyboard("{Enter}");
    await canvas.findByRole("heading", { name: "vatten" });
    const vattenDefinition = lookupDefinition(canvasElement);
    expect(vattenDefinition.querySelector("sub")?.textContent).toBe("2");
    await expect(vattenDefinition).toHaveTextContent(/H2O/);
  },
};

export const FollowedLinks: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "water",
    initialLookupWord: "water",
    initialLookupTrail: ["running", "course", "water"],
    initialLookupTrailIndex: 2,
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("heading", { name: "water" });
    await userEvent.click(canvas.getByRole("button", { name: "Back" }));
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "course" })).toHaveLength(
        2,
      ),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Back" }));
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    expect(canvas.getByRole("button", { name: "Forward" })).toBeEnabled();
    await userEvent.click(canvas.getByRole("button", { name: "Forward" }));
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "course" })).toHaveLength(
        2,
      ),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Back" }));
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    expect(canvas.getByRole("button", { name: "Forward" })).toBeEnabled();
  },
};

export const LookupProblems: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi({
      lookUp: async () => lookupProblemsResponse,
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(/French · français still indexing/);
    await expect(
      canvas.getByText(/German · Deutsch failed to load/),
    ).toBeVisible();
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        3,
      ),
    );
    await waitFor(() =>
      expect(canvasElement).toHaveTextContent(/Action de courir rapidement/),
    );
  },
};

export const LookUpError: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi({
      lookUp: async () => {
        throw new Error("device is busy");
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Look up" });
    await expect(
      await canvas.findByText("Could not look that word up."),
    ).toBeVisible();
    await expect(canvas.getByText("device is busy")).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Try again" }),
    ).toBeVisible();
  },
};

export const HostileMarkup: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "markup",
    initialLookupWord: "markup",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("heading", { name: "markup" });
    const definition = lookupDefinition(canvasElement);
    await waitFor(() =>
      expect(definition).toHaveTextContent(/Safe text before and after/),
    );
    expect(within(definition).queryByRole("img")).toBeNull();
    expect(within(definition).queryByRole("button")).toBeNull();
    expect(
      within(definition).queryByRole("link", { name: "a bad link" }),
    ).toBeNull();
    expect(definition).toHaveTextContent(/styled span/);
    expect(definition).toHaveTextContent(/button text/);
    expect(definition).not.toHaveTextContent(/__pwned/);
    expect(
      definition.querySelector("script, style, img, svg, iframe, a, button"),
    ).toBeNull();
    expect(
      definition.querySelectorAll("[data-definition-placeholder]"),
    ).toHaveLength(2);
    const allowedTags = new Set([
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
    const allowedStyle =
      /^list-style-type:\s*(disc|circle|square|decimal|lower-alpha|upper-alpha|lower-roman|upper-roman|none);?$/;
    for (const element of Array.from(definition.querySelectorAll("*"))) {
      expect(allowedTags.has(element.tagName.toLowerCase())).toBe(true);
      for (const attribute of Array.from(element.attributes)) {
        if (attribute.name === "class") continue;
        if (
          attribute.name === "data-lookup-word" ||
          attribute.name === "data-lookup-index" ||
          attribute.name === "data-definition-placeholder"
        ) {
          continue;
        }
        if (attribute.name === "style") {
          expect(["ol", "ul"]).toContain(element.tagName.toLowerCase());
          expect(allowedStyle.test(attribute.value)).toBe(true);
          continue;
        }
        throw new Error(`unexpected attribute ${attribute.name}`);
      }
    }
    expect((window as Window & { __pwned?: boolean }).__pwned).toBeUndefined();
    await new Promise<void>((resolve) => window.setTimeout(resolve, 150));
    const requests = performance
      .getEntriesByType("resource")
      .map((entry) => entry.name)
      .filter(
        (name) => name.includes("example.com") || name.includes("tracker.png"),
      );
    expect(requests).toEqual([]);
  },
};

export const EnterUsesTypedWord: Story = {
  args: {
    initialTab: "lookup",
    api: lookupSpyApi({
      suggest: async (_token, prefix) =>
        prefix === "runs" ? ["running", "runs"] : [],
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Look up" });
    const input = await canvas.findByRole("combobox", {
      name: "Search dictionaries",
    });
    await userEvent.type(input, "runs");
    const option = await canvas.findByRole("option", { name: "running" });
    await userEvent.hover(option);
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      const calls = lookupCallSignals(args.api.lookUp);
      expect(calls.some((call) => call[1] === "runs")).toBe(true);
      expect(calls.some((call) => call[1] === "running")).toBe(false);
    });
    await expect(
      await canvas.findByRole("heading", { name: "No match for “runs”" }),
    ).toBeVisible();
  },
};

export const SuggestionsDebounced: Story = {
  args: {
    initialTab: "lookup",
    api: lookupSpyApi({
      suggest: async (_token, prefix) =>
        prefix === "run" ? ["run", "running"] : [],
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Look up" });
    const input = await canvas.findByRole("combobox", {
      name: "Search dictionaries",
    });
    await userEvent.type(input, "run");
    await canvas.findByRole("option", { name: "running" });
    const calls = lookupCallSignals(args.api.suggest);
    expect(calls.map((call) => call[1])).toEqual(["run"]);
  },
};

export const StaleSuggestions: Story = {
  args: {
    initialTab: "lookup",
    initialLookupWord: "running",
    api: lookupSpyApi({
      suggest: async (_token, prefix) => {
        if (prefix === "ru") {
          await new Promise<void>((resolve) => window.setTimeout(resolve, 350));
          return ["stale-ru", "stale-run"];
        }
        if (prefix === "run") {
          return Array.from({ length: 10 }, (_, index) => `run${index}`);
        }
        return [];
      },
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Look up" });
    const input = await canvas.findByRole("combobox", {
      name: "Search dictionaries",
    });
    await userEvent.type(input, "ru");
    const suggestSpy = (
      args.api.suggest as unknown as { mock: { calls: unknown[][] } }
    ).mock;
    await waitFor(() =>
      expect(suggestSpy.calls.some((call) => call[1] === "ru")).toBe(true),
    );
    await userEvent.type(input, "n");
    await waitFor(() => expect(canvas.getAllByRole("option")).toHaveLength(8));
    await new Promise<void>((resolve) => window.setTimeout(resolve, 450));
    const options = canvas.getAllByRole("option");
    expect(options).toHaveLength(8);
    expect(
      options.some((option) => option.textContent?.includes("stale")),
    ).toBe(false);
    await expect(
      canvas.getByRole("option", { name: "run0" }),
    ).toBeInTheDocument();
  },
};

function dictionaryChangeFixture() {
  let overviewCalls = 0;
  let runningCalls = 0;
  const initial = overviewWith(
    [{ ...lookupEnglishInstalled, indexing: { indexed: 1, total: 2 } }],
    [],
  );
  const updated = overviewWith([lookupEnglishInstalled, frenchInstalled], []);
  const api = lookupSpyApi({
    getOverview: async () => {
      overviewCalls += 1;
      return overviewCalls === 1 ? initial : updated;
    },
    refresh: async () => initial,
    lookUp: async (_token, word) => {
      if (word.trim() !== "running") return lookupResponseFor(word);
      runningCalls += 1;
      if (runningCalls === 1) {
        return {
          dictionaries: [
            {
              dictionary: "reader-en",
              entries: [{ headword: "running", body: "<p>First answer.</p>" }],
              problem: "unspecified",
              truncated: false,
            },
          ],
          similar: [],
        };
      }
      const delayed = Promise.withResolvers<void>();
      window.setTimeout(delayed.resolve, 500);
      await delayed.promise;
      return {
        dictionaries: [
          {
            dictionary: "reader-en",
            entries: [{ headword: "running", body: "<p>Updated answer.</p>" }],
            problem: "unspecified",
            truncated: false,
          },
        ],
        similar: [],
      };
    },
  });
  return {
    api,
    reset: () => {
      overviewCalls = 0;
      runningCalls = 0;
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.lookUp.mockClear();
      api.suggest.mockClear();
    },
  };
}

const dictionaryChange = dictionaryChangeFixture();

export const DictionaryChangeRefetches: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: dictionaryChange.api,
  },
  beforeEach: dictionaryChange.reset,
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("heading", { name: "running" });
    await waitFor(() =>
      expect(canvasElement).toHaveTextContent(/First answer/),
    );
    await waitFor(
      () => {
        const calls = lookupCallSignals(args.api.lookUp);
        expect(calls.filter((call) => call[1] === "running")).toHaveLength(2);
      },
      { timeout: 4000 },
    );
    expect(canvasElement).toHaveTextContent(/First answer/);
    await waitFor(
      () => expect(canvasElement).toHaveTextContent(/Updated answer/),
      { timeout: 3000 },
    );
  },
};

function sameWordAfterErrorFixture() {
  let calls = 0;
  const api = lookupSpyApi({
    lookUp: async (_token, word) => {
      calls += 1;
      if (calls === 1) throw new Error("device is busy");
      return lookupResponseFor(word);
    },
  });
  return {
    api,
    reset: () => {
      calls = 0;
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.lookUp.mockClear();
      api.suggest.mockClear();
    },
  };
}

const sameWordAfterError = sameWordAfterErrorFixture();

export const SameWordAfterError: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: sameWordAfterError.api,
  },
  beforeEach: sameWordAfterError.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not look that word up.");
    await expect(canvas.getByText("device is busy")).toBeVisible();
    const input = canvas.getByRole("combobox", {
      name: "Search dictionaries",
    });
    await expect(input).toHaveValue("running");
    await userEvent.click(input);
    await userEvent.keyboard("{Enter}");
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    await expect(
      canvas.queryByText("Could not look that word up."),
    ).not.toBeInTheDocument();
  },
};

function errorClearedByNewAnswerFixture() {
  let overviewCalls = 0;
  let runningCalls = 0;
  const indexingInstalled = lookupInstalled.map((dictionary) =>
    dictionary.id === "reader-en"
      ? { ...dictionary, indexing: { indexed: 1, total: 2 } }
      : dictionary,
  );
  const indexingOverview = overviewWith(indexingInstalled);
  const readyOverview = overviewWith(lookupInstalled);
  const api = lookupSpyApi({
    getOverview: async () => {
      overviewCalls += 1;
      return overviewCalls === 1 ? indexingOverview : readyOverview;
    },
    refresh: async () => indexingOverview,
    lookUp: async (_token, word) => {
      if (word.trim() !== "running") return lookupResponseFor(word);
      runningCalls += 1;
      if (runningCalls === 1) throw new Error("dictionary is indexing");
      return lookupResponseFor(word);
    },
  });
  return {
    api,
    reset: () => {
      overviewCalls = 0;
      runningCalls = 0;
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.lookUp.mockClear();
      api.suggest.mockClear();
    },
  };
}

const errorClearedByNewAnswer = errorClearedByNewAnswerFixture();

export const ErrorClearedByNewAnswer: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: errorClearedByNewAnswer.api,
  },
  beforeEach: errorClearedByNewAnswer.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not look that word up.");
    await expect(canvas.getByText("dictionary is indexing")).toBeVisible();
    await waitFor(
      () =>
        expect(
          canvas.getAllByRole("heading", { name: "running" }),
        ).toHaveLength(2),
      { timeout: 4000 },
    );
    await expect(
      canvas.queryByText("Could not look that word up."),
    ).not.toBeInTheDocument();
  },
};

function tooLongFixture(failSingleFirst: boolean) {
  let singleCalls = 0;
  const installed = lookupInstalled.slice(0, 3);
  const overview = overviewWith(installed);
  const shared: LookUpResponse = {
    dictionaries: [
      {
        dictionary: "reader-en",
        entries: [
          { headword: "running", body: "<p>Shared English entry.</p>" },
        ],
        problem: "unspecified",
        truncated: false,
      },
      {
        dictionary: "reader-fr",
        entries: [{ headword: "running", body: "<p>Shared French entry.</p>" }],
        problem: "unspecified",
        truncated: false,
      },
      {
        dictionary: "reader-de",
        entries: [],
        problem: "unspecified",
        truncated: true,
      },
    ],
    similar: [],
  };
  const alone: LookUpResponse = {
    dictionaries: [
      {
        dictionary: "reader-de",
        entries: [{ headword: "running", body: "<p>German alone entry.</p>" }],
        problem: "unspecified",
        truncated: false,
      },
    ],
    similar: [],
  };
  const api = lookupSpyApi({
    getOverview: async () => overview,
    refresh: async () => overview,
    lookUp: async (_token, _word, dictionary) => {
      if (dictionary === "reader-de") {
        singleCalls += 1;
        if (failSingleFirst && singleCalls === 1) {
          throw new Error("device is busy");
        }
        return alone;
      }
      return shared;
    },
  });
  return {
    api,
    reset: () => {
      singleCalls = 0;
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.lookUp.mockClear();
      api.suggest.mockClear();
    },
  };
}

const tooLong = tooLongFixture(false);
const tooLongFails = tooLongFixture(true);

export const TooLongForOneAnswer: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: tooLong.api,
  },
  beforeEach: tooLong.reset,
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(/German · Deutsch: not all entries are shown/);
    await expect(
      canvas.getByText(
        "The answer is too long to show at once. Choose one dictionary to see more of its entries.",
      ),
    ).toBeVisible();
    await expect(canvas.getByText("0+")).toBeVisible();
    await expect(canvas.getByText("2+")).toBeVisible();
    const aside = canvas.getByRole("complementary", { name: "Dictionaries" });
    await userEvent.click(
      within(aside).getByRole("button", { name: /^German/ }),
    );
    await waitFor(() =>
      expect(canvasElement).toHaveTextContent(/German alone entry/),
    );
    await expect(
      canvas.queryByText(/Shared English entry/),
    ).not.toBeInTheDocument();
    expect(
      lookupCallSignals(args.api.lookUp).some(
        (call) => call[1] === "running" && call[2] === "reader-de",
      ),
    ).toBe(true);
    const singleAside = canvas.getByRole("complementary", {
      name: "Dictionaries",
    });
    await userEvent.click(
      within(singleAside).getByRole("button", { name: /^All dictionaries/ }),
    );
    await waitFor(() =>
      expect(canvasElement).toHaveTextContent(/Shared English entry/),
    );
    await expect(
      canvas.queryByText(/German alone entry/),
    ).not.toBeInTheDocument();
  },
};

export const TooLongForOneAnswerFails: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: tooLongFails.api,
  },
  beforeEach: tooLongFails.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(/not all entries are shown/);
    const aside = canvas.getByRole("complementary", { name: "Dictionaries" });
    await userEvent.click(
      within(aside).getByRole("button", { name: /^German/ }),
    );
    await expect(
      await canvas.findByText("Could not look that word up."),
    ).toBeVisible();
    await expect(canvas.getByText("device is busy")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await waitFor(() =>
      expect(canvasElement).toHaveTextContent(/German alone entry/),
    );
    await expect(
      canvas.queryByText("Could not look that word up."),
    ).not.toBeInTheDocument();
  },
};

export const CaseSensitiveCache: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "Polish",
    initialLookupWord: "Polish",
    api: lookupSpyApi({
      lookUp: async (_token, word) => ({
        dictionaries: lookupInstalled.map((dictionary) => ({
          dictionary: dictionary.id,
          entries:
            dictionary.id === "reader-en"
              ? [{ headword: word, body: `<p>${word} entry</p>` }]
              : [],
          problem: "unspecified" as const,
          truncated: false,
        })),
        similar: [],
      }),
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("heading", { name: "Polish" });
    await waitFor(() =>
      expect(canvasElement).toHaveTextContent(/Polish entry/),
    );
    const input = canvas.getByRole("combobox", {
      name: "Search dictionaries",
    });
    await userEvent.clear(input);
    await userEvent.type(input, "polish");
    await userEvent.keyboard("{Enter}");
    await canvas.findByRole("heading", { name: "polish" });
    await waitFor(() => {
      const calls = lookupCallSignals(args.api.lookUp);
      expect(calls.map((call) => call[1])).toEqual(["Polish", "polish"]);
    });
    expect(canvasElement).toHaveTextContent(/polish entry/);
  },
};

export const PhoneLookUp: Story = {
  ...LookUp,
  args: { ...LookUp.args, frame: "phone" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Look up" });
    await waitFor(() =>
      expect(
        canvas.queryByRole("complementary", { name: "Dictionaries" }),
      ).not.toBeInTheDocument(),
    );
    const input = await canvas.findByRole("combobox", {
      name: "Search dictionaries",
    });
    await userEvent.type(input, "running");
    await userEvent.keyboard("{Enter}");
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    await expect(
      canvas.getByRole("combobox", { name: "Dictionary" }),
    ).toBeVisible();
    const trigger = canvas.getByRole("button", { name: /^English/ });
    await expect(trigger).toHaveAttribute("aria-expanded", "true");
    await userEvent.click(trigger);
    await expect(trigger).toHaveAttribute("aria-expanded", "false");
  },
};

export const PhoneOneDictionary: Story = {
  ...OneDictionary,
  args: { ...OneDictionary.args, frame: "phone" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Look up" });
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const selector = canvas.getByRole("combobox", { name: "Dictionary" });
    await userEvent.click(selector);
    const option = await screen.findByRole("option", { name: "English" });
    await userEvent.click(option);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        1,
      ),
    );
    await expect(selector).toHaveTextContent("English");
    expect(canvasElement).not.toHaveTextContent(
      /personal note with line breaks/,
    );
  },
};

export const PhoneNoMatch: Story = {
  ...NoMatch,
  args: { ...NoMatch.args, frame: "phone" },
};

export const PhoneTooLongForOneAnswer: Story = {
  ...TooLongForOneAnswer,
  args: { ...TooLongForOneAnswer.args, frame: "phone" },
  beforeEach: tooLong.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Look up" });
    await canvas.findByText(/German · Deutsch: not all entries are shown/);
    const selector = canvas.getByRole("combobox", { name: "Dictionary" });
    await userEvent.click(selector);
    const option = await screen.findByRole("option", {
      name: "German · Deutsch",
    });
    await userEvent.click(option);
    await waitFor(() =>
      expect(canvasElement).toHaveTextContent(/German alone entry/),
    );
    await expect(
      canvas.queryByText(/Shared English entry/),
    ).not.toBeInTheDocument();
    await userEvent.click(selector);
    const all = await screen.findByRole("option", {
      name: "All dictionaries",
    });
    await userEvent.click(all);
    await waitFor(() =>
      expect(canvasElement).toHaveTextContent(/Shared English entry/),
    );
    await expect(
      canvas.queryByText(/German alone entry/),
    ).not.toBeInTheDocument();
  },
};
