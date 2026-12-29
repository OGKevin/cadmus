import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import type { ComponentProps } from "react";
import { expect, fn, screen, userEvent, waitFor, within } from "storybook/test";
import type {
  AvailableDictionary,
  DictionaryInstall,
  DictionariesOverview,
  InstallOption,
  InstalledDictionary,
} from "@/lib/companion";
import { inDialog } from "@/lib/story-test";
import { CompanionDictionaries, type CompanionDictionariesApi } from "./index";

type Frame = "phone" | "desktop";
type Args = Omit<ComponentProps<typeof CompanionDictionaries>, "api"> & {
  frame: Frame;
  api: CompanionDictionariesApi;
};

const now = Date.now();
const ago = (minutes: number) => new Date(now - minutes * 60_000).toISOString();
const mb = (value: number) => Math.round(value * 1024 * 1024);
const READER_SITE = "https://www.reader-dict.com/";
const LICENCE = "CC BY-SA 4.0";

function readerEntry(
  id: string,
  fromLanguage: string,
  overrides: Partial<AvailableDictionary> = {},
): AvailableDictionary {
  return {
    id,
    source: "readerDictMonolingual",
    fromLanguage,
    toLanguage: fromLanguage,
    headwords: 142_000,
    version: "2025.01",
    released: "2025-01-15T00:00:00Z",
    offersEtymologies: true,
    website: READER_SITE,
    licence: LICENCE,
    ...overrides,
  };
}

const french = readerEntry("reader-fr", "fr");
const german = readerEntry("reader-de", "de", {
  headwords: 186_000,
  version: "2024.11",
  released: "2024-11-20T00:00:00Z",
});
const italian = readerEntry("reader-it", "it", {
  headwords: 128_000,
  version: "2024.12",
  released: "2024-12-05T00:00:00Z",
});
const spanish = readerEntry("reader-es", "es", {
  headwords: 134_000,
  version: "2024.10",
  released: "2024-10-18T00:00:00Z",
});
const dutch = readerEntry("reader-nl", "nl", {
  headwords: 104_000,
  version: "2024.08",
  released: "2024-08-05T00:00:00Z",
  offersEtymologies: false,
});

const extraLanguages: readonly string[] = [
  "sq",
  "ar",
  "hy",
  "eu",
  "be",
  "bn",
  "bs",
  "bg",
  "ca",
  "zh",
  "hr",
  "cs",
  "da",
  "et",
  "fi",
  "gl",
  "ka",
  "el",
  "gu",
  "he",
  "hi",
  "hu",
  "is",
  "id",
  "ga",
  "ja",
  "kk",
  "ko",
  "lv",
  "lt",
  "mk",
  "ms",
  "ml",
  "mt",
  "mn",
  "ne",
  "no",
  "fa",
  "pl",
  "pt",
  "ro",
  "ru",
  "sr",
  "sk",
  "sl",
  "sv",
  "th",
  "tr",
  "uk",
  "ur",
  "vi",
  "cy",
];

const entries: AvailableDictionary[] = [
  french,
  german,
  italian,
  spanish,
  dutch,
  ...extraLanguages.map((code, index) =>
    readerEntry(`reader-${code}`, code, {
      headwords: 20_000 + index * 137,
      version: "2024.01",
      released: "2024-01-18T00:00:00Z",
      offersEtymologies: index % 5 !== 0,
    }),
  ),
];

const AVAILABLE_COUNT = entries.length;
const AVAILABLE_TAB = `Available ${AVAILABLE_COUNT}`;
const PAGE_SIZE = 20;
const SHOW_MORE_STEP = Math.min(PAGE_SIZE, AVAILABLE_COUNT - PAGE_SIZE);

const frenchInstalled: InstalledDictionary = {
  id: "reader-fr",
  source: "readerDictMonolingual",
  label: "French",
  fromLanguage: "fr",
  toLanguage: "fr",
  version: "2024.09",
  availableVersion: "2025.01",
  sizeBytes: mb(31.6),
  etymologies: false,
  indexing: null,
};

const germanInstalled: InstalledDictionary = {
  id: "reader-de",
  source: "readerDictMonolingual",
  label: "German",
  fromLanguage: "de",
  toLanguage: "de",
  version: "2024.11",
  availableVersion: "",
  sizeBytes: mb(3.8),
  etymologies: true,
  indexing: null,
};

const italianInstalled: InstalledDictionary = {
  id: "reader-it",
  source: "readerDictMonolingual",
  label: "Italian",
  fromLanguage: "it",
  toLanguage: "it",
  version: "2024.06",
  availableVersion: "2024.12",
  sizeBytes: mb(28.4),
  etymologies: true,
  indexing: null,
};

const manualInstalled: InstalledDictionary = {
  id: "manual-spanish",
  source: "manual",
  label: "Spanish",
  fromLanguage: "es",
  toLanguage: "es",
  version: "",
  availableVersion: "",
  sizeBytes: mb(18.7),
  etymologies: false,
  indexing: null,
};

const healthySources = [
  {
    source: "readerDictMonolingual" as const,
    checked: ago(5),
    failed: false,
  },
];

function overviewWith(
  installed: InstalledDictionary[] = [
    frenchInstalled,
    germanInstalled,
    italianInstalled,
    manualInstalled,
  ],
  installs: DictionaryInstall[] = [],
  sources = healthySources,
): DictionariesOverview {
  return { installed, installs, sources };
}

const downloading: DictionaryInstall = {
  id: "reader-fr",
  phase: "downloading",
  etymologies: false,
  downloadedBytes: mb(1.8),
  totalBytes: mb(3.8),
  failure: "unspecified",
};

const queued: DictionaryInstall = {
  id: "reader-it",
  phase: "queued",
  etymologies: true,
  downloadedBytes: 0,
  totalBytes: 0,
  failure: "unspecified",
};

const failed: DictionaryInstall = {
  ...downloading,
  phase: "failed",
  downloadedBytes: mb(2.2),
  failure: "insufficientSpace",
};

function apiWith(
  overrides: Partial<CompanionDictionariesApi>,
): CompanionDictionariesApi {
  return {
    getOverview: async () => overviewWith(),
    listAvailable: async () => entries,
    refresh: async () => overviewWith(),
    getInstallOptions: async (_token, id) => {
      if (id === "reader-fr") {
        return [
          { etymologies: false, downloadBytes: mb(31.6) },
          { etymologies: true, downloadBytes: mb(40.1) },
        ];
      }
      if (id === "reader-es") {
        return [
          { etymologies: false, downloadBytes: mb(30.1) },
          { etymologies: true, downloadBytes: mb(38.4) },
        ];
      }
      return [];
    },
    install: async (_token, id, etymologies) =>
      overviewWith(
        [frenchInstalled, germanInstalled, italianInstalled, manualInstalled],
        [
          {
            id,
            phase: "queued",
            etymologies,
            downloadedBytes: 0,
            totalBytes: 0,
            failure: "unspecified",
          },
        ],
      ),
    cancel: async () => overviewWith(),
    remove: async (_token, id) =>
      overviewWith(
        [
          frenchInstalled,
          germanInstalled,
          italianInstalled,
          manualInstalled,
        ].filter((item) => item.id !== id),
      ),
    ...overrides,
  };
}

function spyApi(overrides: Partial<CompanionDictionariesApi> = {}) {
  const api = apiWith(overrides);
  return {
    getOverview: fn((token: string) => api.getOverview(token)),
    listAvailable: fn((token: string) => api.listAvailable(token)),
    refresh: fn((token: string) => api.refresh(token)),
    getInstallOptions: fn((token: string, id: string) =>
      api.getInstallOptions(token, id),
    ),
    install: fn((token: string, id: string, etymologies: boolean) =>
      api.install(token, id, etymologies),
    ),
    cancel: fn((token: string, id: string) => api.cancel(token, id)),
    remove: fn((token: string, id: string) => api.remove(token, id)),
  };
}

function fixedOverviewApi(overview: DictionariesOverview) {
  return spyApi({
    getOverview: async () => overview,
    refresh: async () => overview,
  });
}

function overviewApi(...installs: DictionaryInstall[]) {
  return fixedOverviewApi(overviewWith(undefined, installs));
}

function pollRecoversFixture() {
  let calls = 0;
  const overview = overviewWith(undefined, [downloading]);
  const api = spyApi({
    getOverview: async () => {
      calls += 1;
      if (calls === 2) throw new Error("device is busy");
      return overview;
    },
    refresh: async () => overview,
  });
  return {
    api,
    reset: () => {
      calls = 0;
      api.getOverview.mockClear();
      api.refresh.mockClear();
    },
  };
}

const pollRecovers = pollRecoversFixture();

function stalePollFixture() {
  let calls = 0;
  let installed = false;
  let resolveHeld: ((overview: DictionariesOverview) => void) | null = null;
  let held: Promise<DictionariesOverview> | null = null;
  const current = () =>
    overviewWith(undefined, installed ? [downloading, queued] : [downloading]);
  const api = spyApi({
    getOverview: () => {
      calls += 1;
      if (calls === 2) {
        const deferred = Promise.withResolvers<DictionariesOverview>();
        held = deferred.promise;
        resolveHeld = deferred.resolve;
        return held;
      }
      return Promise.resolve(current());
    },
    refresh: async () => current(),
    install: async (_token, id, etymologies) => {
      installed = true;
      return overviewWith(undefined, [
        downloading,
        { ...queued, id, etymologies },
      ]);
    },
  });
  return {
    api,
    calls: () => calls,
    pending: () => ({ resolve: resolveHeld, promise: held }),
    reset: () => {
      calls = 0;
      installed = false;
      resolveHeld = null;
      held = null;
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.install.mockClear();
    },
  };
}

const stalePoll = stalePollFixture();

function updateAllPartlyFailsFixture() {
  let calls = 0;
  let current = overviewWith();
  const api = spyApi({
    getOverview: async () => current,
    refresh: async () => current,
    install: async (_token, id, etymologies) => {
      calls += 1;
      if (calls === 2) throw new Error("install failed");
      current = overviewWith(undefined, [
        {
          id,
          phase: "queued",
          etymologies,
          downloadedBytes: 0,
          totalBytes: 0,
          failure: "unspecified",
        },
      ]);
      return current;
    },
  });
  return {
    api,
    reset: () => {
      calls = 0;
      current = overviewWith();
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.install.mockClear();
    },
  };
}

const updateAllPartlyFails = updateAllPartlyFailsFixture();

function etymologyLateFixture() {
  const pending = new Map<
    string,
    {
      resolve: (options: InstallOption[]) => void;
      promise: Promise<InstallOption[]>;
    }
  >();
  const api = spyApi({
    getInstallOptions: (_token, id) => {
      const deferred = Promise.withResolvers<InstallOption[]>();
      pending.set(id, {
        resolve: deferred.resolve,
        promise: deferred.promise,
      });
      return deferred.promise;
    },
  });
  return {
    api,
    pending,
    reset: () => {
      pending.clear();
      api.getInstallOptions.mockClear();
    },
  };
}

const etymologyLate = etymologyLateFixture();

const withFrame: Decorator = (Story, context) =>
  context.args.frame === "desktop" ? (
    <div className="mx-auto max-w-[1280px] overflow-hidden rounded-xl border border-kumo-line">
      <div className="flex items-center gap-2 border-b border-kumo-line bg-kumo-tint px-4 py-2">
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="ml-3 flex-1 rounded-md bg-kumo-base px-3 py-1 text-xs text-kumo-subtle">
          http://cadmus.local/en/companion/#dictionaries
        </span>
      </div>
      <div className="p-8">
        <Story />
      </div>
    </div>
  ) : (
    <div className="mx-auto max-w-[400px] rounded-[2.5rem] border-8 border-kumo-fill p-1">
      <Story />
    </div>
  );

const meta: Meta<Args> = {
  title: "Companion/Dictionaries/Page",
  component: CompanionDictionaries,
  decorators: [withFrame],
  render: ({ frame, ...props }) => (
    <CompanionDictionaries key={frame} {...props} />
  ),
  args: { frame: "desktop", token: "123456", api: apiWith({}) },
  argTypes: {
    frame: { control: "inline-radio", options: ["phone", "desktop"] },
    api: { control: false },
    initialTab: {
      control: "inline-radio",
      options: ["installed", "available"],
    },
  },
};

export default meta;
type Story = StoryObj<Args>;

function progress(canvasElement: HTMLElement) {
  const heading = within(canvasElement).getByRole("heading", {
    name: "In progress",
  });
  const section = heading.closest("section");
  if (!section) throw new Error("progress section not found");
  return within(section);
}

function installedRow(canvasElement: HTMLElement, name: string) {
  const button = within(canvasElement).getByRole("button", { name });
  const row = button.closest("tr, li") as HTMLElement | null;
  if (!row) throw new Error(`installed row ${name} not found`);
  return within(row);
}

async function openInstalledDialog(
  canvasElement: HTMLElement,
  name: string,
  action: string,
) {
  await userEvent.click(
    installedRow(canvasElement, name).getByRole("button", { name: action }),
  );
}

export const Loading: Story = {
  args: {
    api: spyApi({
      getOverview: () => new Promise<DictionariesOverview>(() => undefined),
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByLabelText("Loading dictionaries."),
    ).toBeVisible();
    await expect(canvas.queryByRole("tab")).not.toBeInTheDocument();
  },
};

export const LoadError: Story = {
  args: {
    api: spyApi({
      getOverview: async () => {
        throw Object.assign(new Error("device is busy"), {
          code: "unavailable",
        });
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not load dictionaries.");
    await expect(canvas.getByText("device is busy")).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Try again" }),
    ).toBeVisible();
  },
};

export const Loaded: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Installed 4" });
    await expect(
      canvas.getByRole("tab", { name: AVAILABLE_TAB }),
    ).toBeInTheDocument();
    await expect(canvas.getByText("Installed dictionaries")).toBeVisible();
    await expect(
      canvas.getAllByText("With etymologies").length,
    ).toBeGreaterThan(0);
    await expect(canvas.getByText("Added manually")).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Update all (2)" }),
    ).toBeVisible();
    await expect(args.api.getOverview).toHaveBeenCalledOnce();
    await expect(args.api.listAvailable).toHaveBeenCalledTimes(2);
    await expect(args.api.refresh).toHaveBeenCalledOnce();
  },
};

export const Refresh: Story = {
  args: { initialTab: "available", api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await userEvent.click(canvas.getByRole("button", { name: "Refresh" }));
    await waitFor(() => expect(args.api.refresh).toHaveBeenCalledTimes(2));
    await expect(args.api.listAvailable).toHaveBeenCalledTimes(3);
  },
};

export const RefreshError: Story = {
  args: {
    api: spyApi({
      refresh: async () => {
        throw new Error("source check failed");
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not check the Dictionary sources.");
    await expect(canvas.getByText("source check failed")).toBeVisible();
  },
};

export const PollRecovers: Story = {
  args: { api: pollRecovers.api },
  beforeEach: pollRecovers.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not load dictionaries.", undefined, {
      timeout: 4000,
    });
    await expect(canvas.getByText("device is busy")).toBeVisible();
    await waitFor(
      () =>
        expect(
          canvas.queryByText("Could not load dictionaries."),
        ).not.toBeInTheDocument(),
      { timeout: 4000 },
    );
  },
};

export const EmptyInstalled: Story = {
  args: { api: fixedOverviewApi(overviewWith([], [], healthySources)) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("No dictionaries installed");
    await userEvent.click(
      canvas.getByRole("button", { name: "Browse available dictionaries" }),
    );
    await expect(
      canvas.getByRole("tab", { name: AVAILABLE_TAB }),
    ).toHaveAttribute("aria-selected", "true");
  },
};

export const CompactCards: Story = {
  args: { frame: "phone" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Installed 4" });
    await waitFor(() =>
      expect(canvas.queryByRole("table")).not.toBeInTheDocument(),
    );
    await expect(
      canvas.getByRole("button", { name: "French · français" }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("tab", { name: AVAILABLE_TAB }));
    await waitFor(() =>
      expect(canvas.queryByRole("table")).not.toBeInTheDocument(),
    );
  },
};

export const UpdateOne: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: "Update all (2)" });
    await userEvent.click(
      installedRow(canvasElement, "French · français").getByRole("button", {
        name: "Update",
      }),
    );
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-fr",
      false,
    );
    await expect(progress(canvasElement).getByText("Queued")).toBeVisible();
  },
};

export const UpdateAll: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Update all (2)" }),
    );
    await waitFor(() => expect(args.api.install).toHaveBeenCalledTimes(2));
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-fr",
      false,
    );
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-it",
      true,
    );
  },
};

export const UpdateAllPartlyFails: Story = {
  args: { api: updateAllPartlyFails.api },
  beforeEach: updateAllPartlyFails.reset,
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Update all (2)" }),
    );
    await waitFor(() => expect(args.api.install).toHaveBeenCalledTimes(2));
    await canvas.findByText("The e-reader could not do that.");
    await expect(canvas.getByText("install failed")).toBeVisible();
    await expect(progress(canvasElement).getByText("Queued")).toBeVisible();
  },
};

export const StalePoll: Story = {
  args: { api: stalePoll.api },
  beforeEach: stalePoll.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Installed 4" });
    await waitFor(() => expect(stalePoll.calls()).toBe(2), { timeout: 4000 });
    await userEvent.click(
      installedRow(canvasElement, "Italian · italiano").getByRole("button", {
        name: "Update",
      }),
    );
    const section = progress(canvasElement);
    await section.findByText("Queued");
    const pending = stalePoll.pending();
    if (!pending.resolve || !pending.promise) {
      throw new Error("poll response was not held");
    }
    pending.resolve(overviewWith());
    await pending.promise;
    await waitFor(() => expect(stalePoll.calls()).toBeGreaterThanOrEqual(3), {
      timeout: 4000,
    });
    await expect(section.getByText("Queued")).toBeVisible();
  },
};

export const Indexing: Story = {
  args: {
    api: fixedOverviewApi(
      overviewWith([
        {
          ...frenchInstalled,
          version: "2025.01",
          availableVersion: "",
          indexing: { indexed: 6200, total: 12_400 },
        },
      ]),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Indexing 6,200 of 12,400");
    await expect(canvas.getByRole("progressbar")).toHaveAttribute(
      "aria-valuenow",
      "6200",
    );
  },
};

export const Available: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(canvas.getByText("French · français")).toBeVisible();
    await expect(canvas.getByText("German · Deutsch")).toBeVisible();
    await expect(canvas.getByText("142,000")).toBeVisible();
    await expect(
      canvas.queryByRole("columnheader", { name: "Size" }),
    ).toBeNull();
    await expect(
      canvas.queryByRole("combobox", { name: "Dictionary source" }),
    ).toBeNull();
    await expect(
      canvas.getAllByRole("button", { name: "Install" }).length,
    ).toBeGreaterThan(0);
  },
};

export const Search: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.type(
      await canvas.findByRole("textbox", { name: "Search dictionaries" }),
      "fran",
    );
    await expect(canvas.getByText("Showing 1 of 1 dictionaries")).toBeVisible();
    await expect(canvas.getByText("French · français")).toBeVisible();
    await expect(
      canvas.queryByText("German · Deutsch"),
    ).not.toBeInTheDocument();
  },
};

export const LanguageFilter: Story = {
  args: { initialTab: "available", initialLanguage: "fr" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(canvas.getByText("Showing 1 of 1 dictionaries")).toBeVisible();
    await expect(canvas.getByText("French · français")).toBeVisible();
    await expect(
      canvas.getByRole("combobox", { name: "Language" }),
    ).toHaveValue("French");
  },
};

export const LanguageSearch: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const input = canvas.getByRole("combobox", { name: "Language" });
    await userEvent.click(input);
    await userEvent.type(input, "Germ");
    const option = await screen.findByRole("option", { name: "German" });
    await userEvent.click(option);
    await expect(canvas.getByText("Showing 1 of 1 dictionaries")).toBeVisible();
    await expect(input).toHaveValue("German");
  },
};

export const InstalledMarker: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(canvas.getAllByText("Installed").length).toBeGreaterThan(0);
    const row = canvas
      .getByRole("button", { name: "French · français" })
      .closest("tr");
    if (!row) throw new Error("French entry is not in a row");
    await expect(
      within(row).queryByRole("button", { name: "Install" }),
    ).toBeNull();
  },
};

export const NoMatches: Story = {
  args: { initialTab: "available", initialSearch: "nowhere" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("No dictionaries match your filters");
    await expect(canvas.getByText("Showing 0 of 0 dictionaries")).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Clear filters" }),
    );
    await expect(
      canvas.getByRole("textbox", { name: "Search dictionaries" }),
    ).toHaveValue("");
    await expect(
      canvas.getByText(
        `Showing ${PAGE_SIZE} of ${AVAILABLE_COUNT} dictionaries`,
      ),
    ).toBeVisible();
  },
};

export const ShowMore: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(
      canvas.getByText(
        `Showing ${PAGE_SIZE} of ${AVAILABLE_COUNT} dictionaries`,
      ),
    ).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: `Show ${SHOW_MORE_STEP} more` }),
    );
    await expect(
      canvas.getByText(
        `Showing ${PAGE_SIZE + SHOW_MORE_STEP} of ${AVAILABLE_COUNT} dictionaries`,
      ),
    ).toBeVisible();
  },
};

const sourceFailedOverview = () =>
  overviewWith(
    undefined,
    [],
    [{ source: "readerDictMonolingual", checked: ago(60), failed: true }],
  );

const sourceFailedApi = fixedOverviewApi(sourceFailedOverview());

export const SourceFailed: Story = {
  args: { api: sourceFailedApi },
  beforeEach: () => {
    sourceFailedApi.refresh.mockClear();
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("reader.dict monolingual could not be checked");
    await expect(
      canvas.getByText(/Showing the list checked .* ago/),
    ).toBeVisible();
    const retry = canvas.getByRole("button", { name: "Try again" });
    await waitFor(() => expect(args.api.refresh).toHaveBeenCalledOnce());
    await expect(retry).toBeEnabled();
    await userEvent.click(retry);
    await waitFor(() => expect(args.api.refresh).toHaveBeenCalledTimes(2));
  },
};

export const SourceNeverChecked: Story = {
  args: {
    api: fixedOverviewApi(
      overviewWith(
        undefined,
        [],
        [{ source: "readerDictMonolingual", checked: "", failed: true }],
      ),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("reader.dict monolingual could not be checked");
    await expect(
      canvas.getByText(
        "Its list has not been loaded yet. Other Dictionary sources are still available.",
      ),
    ).toBeVisible();
  },
};

export const TwoInstalls: Story = {
  args: { api: overviewApi(downloading, queued) },
  play: async ({ canvasElement }) => {
    const section = progress(canvasElement);
    await section.findByText("Queued");
    await expect(section.getByRole("meter")).toBeInTheDocument();
    await expect(section.getByText("1.8 MB of 3.8 MB")).toBeVisible();
    await expect(section.getByText("Downloading")).toBeVisible();
    await expect(
      section.getAllByRole("button", { name: "Cancel" }),
    ).toHaveLength(2);
    await expect(
      section.getByText(
        "Installs stop when Companion is closed on the e-reader.",
      ),
    ).toBeVisible();
  },
};

export const CancelInstall: Story = {
  args: { api: overviewApi(downloading, queued) },
  play: async ({ args, canvasElement }) => {
    const section = progress(canvasElement);
    const row = await section.findByText("French · français");
    const item = row.closest("li");
    if (!item) throw new Error("install row not found");
    await userEvent.click(within(item).getByRole("button", { name: "Cancel" }));
    await expect(args.api.cancel).toHaveBeenCalledWith("123456", "reader-fr");
  },
};

export const InstallFailed: Story = {
  args: { api: overviewApi(failed) },
  play: async ({ canvasElement }) => {
    const section = progress(canvasElement);
    await section.findByText(/There is not enough space on the e-reader/);
    await expect(section.getByRole("button", { name: "Retry" })).toBeVisible();
    await expect(
      section.getByRole("button", { name: "Dismiss" }),
    ).toBeVisible();
    await expect(section.queryByRole("button", { name: "Cancel" })).toBeNull();
  },
};

export const RetryInstall: Story = {
  args: { api: overviewApi(failed) },
  play: async ({ args, canvasElement }) => {
    const section = progress(canvasElement);
    await userEvent.click(
      await section.findByRole("button", { name: "Retry" }),
    );
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-fr",
      false,
    );
  },
};

export const DismissFailed: Story = {
  args: { api: overviewApi({ ...failed, failure: "damaged" }) },
  play: async ({ args, canvasElement }) => {
    const section = progress(canvasElement);
    await section.findByText(
      /The download is damaged and could not be unpacked/,
    );
    await userEvent.click(section.getByRole("button", { name: "Dismiss" }));
    await expect(args.api.cancel).toHaveBeenCalledWith("123456", "reader-fr");
  },
};

export const Install: Story = {
  args: { initialTab: "available", api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const row = canvas
      .getByRole("button", { name: "Dutch · Nederlands" })
      .closest("tr");
    if (!row) throw new Error("Dutch entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Install" }));
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-nl",
      false,
    );
    await expect(progress(canvasElement).getByText("Queued")).toBeVisible();
  },
};

export const EtymologyChoice: Story = {
  args: { initialTab: "available", initialSearch: "espanol" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const row = canvas
      .getByRole("button", { name: "Spanish · español" })
      .closest("tr");
    if (!row) throw new Error("Spanish entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Install" }));
    const dialog = await inDialog();
    await dialog.findByRole("heading", { name: "Include etymologies?" });
    await dialog.findByText("30 MB download · default");
    await dialog.findByText("38 MB download");
    await expect(
      dialog.getByRole("radio", { name: /Without etymologies/ }),
    ).toBeChecked();
  },
};

export const EtymologyLateAnswer: Story = {
  args: { initialTab: "available", api: etymologyLate.api },
  beforeEach: etymologyLate.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const arabicRow = canvas
      .getByRole("button", { name: /^Arabic/ })
      .closest("tr");
    if (!arabicRow) throw new Error("Arabic entry is not in a row");
    await userEvent.click(
      within(arabicRow).getByRole("button", { name: "Install" }),
    );
    const first = await inDialog();
    await first.findByRole("heading", { name: "Include etymologies?" });
    await userEvent.click(first.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    const armenianRow = canvas
      .getByRole("button", { name: /^Armenian/ })
      .closest("tr");
    if (!armenianRow) throw new Error("Armenian entry is not in a row");
    await userEvent.click(
      within(armenianRow).getByRole("button", { name: "Install" }),
    );
    const dialog = await inDialog();
    const second = etymologyLate.pending.get("reader-hy");
    const stale = etymologyLate.pending.get("reader-ar");
    if (!second || !stale)
      throw new Error("install options were not requested");
    second.resolve([
      { etymologies: false, downloadBytes: mb(11) },
      { etymologies: true, downloadBytes: mb(12) },
    ]);
    await second.promise;
    await dialog.findByText("11 MB download · default");
    stale.resolve([
      { etymologies: false, downloadBytes: mb(31.6) },
      { etymologies: true, downloadBytes: mb(40.1) },
    ]);
    await stale.promise;
    await new Promise(requestAnimationFrame);
    await expect(dialog.getByText("11 MB download · default")).toBeVisible();
    await expect(
      dialog.queryByText("32 MB download · default"),
    ).not.toBeInTheDocument();
  },
};

export const InstallWithEtymologies: Story = {
  args: { initialTab: "available", initialSearch: "espanol", api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const row = canvas
      .getByRole("button", { name: "Spanish · español" })
      .closest("tr");
    if (!row) throw new Error("Spanish entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Install" }));
    const dialog = await inDialog();
    await userEvent.click(
      dialog.getByRole("radio", { name: /With etymologies/ }),
    );
    await userEvent.click(dialog.getByRole("button", { name: "Install" }));
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-es",
      true,
    );
  },
};

export const EtymologySizesUnavailable: Story = {
  args: {
    initialTab: "available",
    initialSearch: "espanol",
    api: spyApi({
      getInstallOptions: async () => {
        throw new Error("sizes unavailable");
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const row = canvas
      .getByRole("button", { name: "Spanish · español" })
      .closest("tr");
    if (!row) throw new Error("Spanish entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Install" }));
    const dialog = await inDialog();
    await dialog.findByText("Download sizes are unavailable.");
  },
};

export const Details: Story = {
  args: { api: spyApi() },
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "French · français", "Details");
    const dialog = await inDialog();
    await dialog.findByText(LICENCE);
    await dialog.findByText("142,000");
    await dialog.findByText("32 MB");
    await dialog.findByRole("button", {
      name: "Download again with etymologies",
    });
  },
};

export const DetailsNotInstalled: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const row = canvas
      .getByRole("button", { name: "Dutch · Nederlands" })
      .closest("tr");
    if (!row) throw new Error("Dutch entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Details" }));
    const dialog = await inDialog();
    await dialog.findByText(LICENCE);
    await expect(
      dialog.queryByText("Size on the e-reader"),
    ).not.toBeInTheDocument();
    await dialog.findByRole("link", { name: "Visit website" });
  },
};

export const DownloadAgain: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    await openInstalledDialog(canvasElement, "French · français", "Details");
    const dialog = await inDialog();
    await userEvent.click(
      dialog.getByRole("button", { name: "Download again with etymologies" }),
    );
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-fr",
      true,
    );
  },
};

export const DeleteConfirm: Story = {
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "French · français", "Delete");
    const dialog = await within(document.body).findByRole("alertdialog");
    await within(dialog).findByRole("heading", {
      name: "Delete French · français?",
    });
    await within(dialog).findByText(
      "Remove French · français from the e-reader? You can install it again from its Dictionary source.",
    );
  },
};

export const ConfirmDelete: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    await openInstalledDialog(canvasElement, "French · français", "Delete");
    const dialog = await within(document.body).findByRole("alertdialog");
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Delete" }),
    );
    await expect(args.api.remove).toHaveBeenCalledWith("123456", "reader-fr");
    await waitFor(() =>
      expect(document.querySelector('[role="alertdialog"]')).toBeNull(),
    );
    await userEvent.click(
      within(canvasElement).getByRole("tab", { name: AVAILABLE_TAB }),
    );
    await expect(
      within(canvasElement).getByRole("tab", { name: AVAILABLE_TAB }),
    ).toHaveAttribute("aria-selected", "true");
  },
};

export const ManualDelete: Story = {
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "Spanish", "Delete");
    const dialog = await within(document.body).findByRole("alertdialog");
    await within(dialog).findByText(
      "Cadmus cannot download this Manually added dictionary again.",
    );
    await within(dialog).findByText(
      "Remove Spanish from the e-reader? This is a Manually added dictionary.",
    );
  },
};

export const EtymologyCanceled: Story = {
  args: { initialTab: "available", initialSearch: "espanol", api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const row = canvas
      .getByRole("button", { name: "Spanish · español" })
      .closest("tr");
    if (!row) throw new Error("Spanish entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Install" }));
    const dialog = await inDialog();
    await dialog.findByRole("heading", { name: "Include etymologies?" });
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Refresh" }));
    await expect(args.api.refresh).toHaveBeenCalledTimes(2);
  },
};

export const DetailsClosed: Story = {
  args: { api: spyApi() },
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "German · Deutsch", "Details");
    const dialog = await inDialog();
    await dialog.findByText(LICENCE);
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    await userEvent.click(
      within(canvasElement).getByRole("tab", { name: AVAILABLE_TAB }),
    );
    await expect(
      within(canvasElement).getByRole("tab", { name: AVAILABLE_TAB }),
    ).toHaveAttribute("aria-selected", "true");
  },
};

export const PhoneTwoInstalls: Story = {
  ...TwoInstalls,
  args: { ...TwoInstalls.args, frame: "phone" },
};

const phoneSourceFailedApi = fixedOverviewApi(sourceFailedOverview());

export const PhoneSourceFailed: Story = {
  ...SourceFailed,
  args: {
    ...SourceFailed.args,
    frame: "phone",
    api: phoneSourceFailedApi,
  },
  beforeEach: () => {
    phoneSourceFailedApi.refresh.mockClear();
  },
};

export const PhoneSourceNeverChecked: Story = {
  ...SourceNeverChecked,
  args: { ...SourceNeverChecked.args, frame: "phone" },
};

export const PhoneInstallFailed: Story = {
  ...InstallFailed,
  args: { ...InstallFailed.args, frame: "phone" },
};
