import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import type { ComponentProps } from "react";
import {
  expect,
  fireEvent,
  fn,
  screen,
  userEvent,
  waitFor,
  within,
} from "storybook/test";
import type {
  AvailableDictionary,
  DictionaryInstall,
  DictionariesOverview,
  InstallOption,
  InstalledDictionary,
} from "@/lib/companion";
import type { LookUpResponse } from "@/lib/companion-dictionary-lookup";
import { inDialog } from "@/lib/story-test";
import { CompanionDictionaries, type CompanionDictionariesApi } from "./index";
import type { CompanionUploadApi } from "./upload";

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
    kind: "monolingual",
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
  kind: "monolingual",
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
  kind: "monolingual",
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
  kind: "monolingual",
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
  kind: "unspecified",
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
    lookUp: async () => ({ dictionaries: [], similar: [] }),
    suggest: async () => [],
    ...overrides,
  };
}

function spyOf(api: CompanionDictionariesApi) {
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
    lookUp: fn(
      (
        token: string,
        word: string,
        dictionary?: string,
        signal?: AbortSignal,
      ) => api.lookUp(token, word, dictionary, signal),
    ),
    suggest: fn(
      (
        token: string,
        prefix: string,
        dictionary?: string,
        signal?: AbortSignal,
      ) => api.suggest(token, prefix, dictionary, signal),
    ),
  };
}

function spyApi(overrides: Partial<CompanionDictionariesApi> = {}) {
  return spyOf(apiWith(overrides));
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

const lookupEnglishInstalled: InstalledDictionary = {
  id: "reader-en",
  source: "readerDictMonolingual",
  label: "English",
  fromLanguage: "en",
  toLanguage: "en",
  version: "2025.01",
  availableVersion: "",
  sizeBytes: mb(91.4),
  etymologies: false,
  indexing: null,
  kind: "monolingual",
};

const lookupManualInstalled: InstalledDictionary = {
  id: "manual-notes",
  source: "manual",
  label: "My vocabulary",
  fromLanguage: "",
  toLanguage: "",
  version: "",
  availableVersion: "",
  sizeBytes: mb(2.1),
  etymologies: false,
  indexing: null,
  kind: "unspecified",
};

const lookupInstalled: InstalledDictionary[] = [
  lookupEnglishInstalled,
  frenchInstalled,
  germanInstalled,
  italianInstalled,
  lookupManualInstalled,
];

const runningEnglishBody = `<p><b>Noun</b></p>
<ol>
<li><i>(sports)</i> The act of moving quickly on foot, especially over a course.</li>
<ol style="list-style-type:lower-alpha"><li><dd class="semantic-relation">Synonyms: jogging, racing</dd></li></ol>
<li><i>(of a machine)</i> Working or operating continuously.</li>
</ol>
<p><b>Adjective</b></p>
<p>Flowing, as in running water; a runner runs daily. <svg width="20" height="10"><path d="M0 0 L20 10" /></svg></p>`;

const longEnglishBody = `<p><b>Adjective</b></p>
<ol>
<li>Measuring a great distance from end to end; extending far in space or time.</li>
<li>Lasting or taking a great amount of time; prolonged beyond what is usual.</li>
<li>Having a specified extent in time or space, often used in compounds.</li>
<li>Detailed and thorough, as in a long entry with many senses, examples, and notes.</li>
<li>Of a vowel, pronounced for a relatively long time.</li>
<li>Extending beyond the usual limit in length or duration.</li>
<li>Continuing for a great distance in a particular direction.</li>
</ol>
<p><b>Usage note</b></p>
<p>This entry is intentionally long so the page can show the shortened state with a Show more button.</p>`;

const hostileBody = `<p>Safe text before<script>window.__pwned = true</script><style>body { display: none }</style> and after.</p>
<p onclick="window.__pwned = true"><b>Bold</b> with <a href="javascript:window.__pwned = true">a bad link</a>, <img src="https://example.com/tracker.png" alt="remote"> and <span style="color:red;position:fixed">styled span</span>.</p>
<p>Reference: lookup and <button onclick="alert(1)">button text</button>.</p>
<p>Formula: <svg width="20" height="10"><path d="M0 0 L20 10" /></svg></p>`;

const realSwedishInstalled: InstalledDictionary = {
  id: "reader-sv",
  source: "readerDictMonolingual",
  label: "Swedish",
  fromLanguage: "sv",
  toLanguage: "sv",
  version: "2024.06",
  availableVersion: "",
  sizeBytes: mb(72.4),
  etymologies: false,
  indexing: null,
  kind: "monolingual",
};

const realEsperantoInstalled: InstalledDictionary = {
  id: "reader-eo",
  source: "readerDictMonolingual",
  label: "Esperanto",
  fromLanguage: "eo",
  toLanguage: "eo",
  version: "2024.06",
  availableVersion: "",
  sizeBytes: mb(41.2),
  etymologies: false,
  indexing: null,
  kind: "monolingual",
};

const realEntryBodies: Record<
  string,
  { dictionary: string; headword: string; body: string }
> = {
  knabo: {
    dictionary: "reader-eo",
    headword: "knabo",
    body: "knab + o\n<p><b>Signifo</b></p><ol><li>Virseksa infano.</li></ol>",
  },
  hus: {
    dictionary: "reader-sv",
    headword: "hus",
    body: `/hʉːs/
<p><b>Substantiv</b></p><ol><li>byggnad med typiskt utseende som på insidan ofta är uppdelat i mindre rum och som främst är avsett för människor att bo eller arbeta eller vistas i</li><li>(<i>äldre lagspråk</i>) fastighet</li><li>adelssläkt; dynasti; främst använt i bestämd form</li><li>konsert- eller teaterlokal, i uttryck om hur välbesökt den är: fullt hus = utsålt, halvt hus; jämför Folkets hus</li><li>en art <i>(Huso huso)</i> inom fiskfamiljen störfiskar (Acipenseridae); individ av arten hus</li><ol style="list-style-type:lower-alpha"><li><dd class="semantic-relation template-synonymer">Synonymer: beluga</dd></li></ol></ol>`,
  },
  vatten: {
    dictionary: "reader-sv",
    headword: "vatten",
    body: `/ˈvatː.ɛn/
<p><b>Substantiv</b></p><ol><li><i>(kemi, allmänt)</i> en färg-, lukt- och smaklös vätska; kemisk förening mellan väte och syre, bestående av två väte- och en syreatom (H<sub>2</sub>O), diväteoxid</li><li><i>(naturgeografi)</i> sjö eller dylikt vattenfyllt område</li></ol>`,
  },
};

const lookupEntryFixtures: Record<
  string,
  Array<{ dictionary: string; headword: string; body: string }>
> = {
  running: [
    {
      dictionary: "reader-en",
      headword: "running",
      body: runningEnglishBody,
    },
    {
      dictionary: "manual-notes",
      headword: "running",
      body: "running\npersonal note with line breaks\nanother line",
    },
  ],
  course: [
    {
      dictionary: "reader-en",
      headword: "course",
      body: "<p><b>Noun</b></p><ol><li>The path or direction along which something moves. See running and water.</li><li>A unit of study.</li></ol>",
    },
    {
      dictionary: "reader-fr",
      headword: "course",
      body: "<p><b>Nom féminin</b></p><ol><li>Action de courir rapidement.</li><li>Compétition de vitesse ; voir marathon.</li></ol>",
    },
  ],
  water: [
    {
      dictionary: "reader-en",
      headword: "water",
      body: "<p><b>Noun</b></p><ol><li>The clear liquid that forms rivers and seas.</li><li>See course and running.</li></ol>",
    },
  ],
  run: [
    {
      dictionary: "reader-en",
      headword: "run",
      body: "<p><b>Verb</b></p><ol><li>To move quickly on foot; see running and jog.</li><li>To manage or operate.</li></ol>",
    },
  ],
  long: [
    {
      dictionary: "reader-en",
      headword: "long",
      body: longEnglishBody,
    },
  ],
  markup: [
    {
      dictionary: "manual-notes",
      headword: "markup",
      body: hostileBody,
    },
  ],
};

const lookupSimilarFixtures: Record<string, string[]> = {
  runs: ["run", "running"],
  runing: ["running", "run"],
  waterfall: ["water"],
};

function lookupResponseFor(word: string): LookUpResponse {
  const entries = lookupEntryFixtures[word.trim().toLowerCase()] ?? [];
  const dictionaries = lookupInstalled.map((dictionary) => ({
    dictionary: dictionary.id,
    entries: entries
      .filter((entry) => entry.dictionary === dictionary.id)
      .map((entry) => ({ headword: entry.headword, body: entry.body })),
    problem: "unspecified" as const,
    truncated: false,
  }));
  const similar =
    entries.length === 0
      ? (lookupSimilarFixtures[word.trim().toLowerCase()] ?? [])
      : [];
  return { dictionaries, similar };
}

const lookupProblemsResponse: LookUpResponse = {
  dictionaries: lookupInstalled.map((dictionary) => {
    const base = lookupResponseFor("running").dictionaries.find(
      (match) => match.dictionary === dictionary.id,
    );
    if (dictionary.id === "reader-fr") {
      return {
        dictionary: dictionary.id,
        entries: [
          {
            headword: "running",
            body: "<p><b>Nom</b></p><ol><li>Action de courir rapidement.</li></ol>",
          },
        ],
        problem: "indexing" as const,
        truncated: false,
      };
    }
    if (dictionary.id === "reader-de") {
      return {
        dictionary: dictionary.id,
        entries: [],
        problem: "unreadable" as const,
        truncated: false,
      };
    }
    return (
      base ?? {
        dictionary: dictionary.id,
        entries: [],
        problem: "unspecified" as const,
        truncated: false,
      }
    );
  }),
  similar: [],
};

const lookupSuggestions: Record<string, string[]> = {
  run: ["run", "running"],
};

function lookupApiWith(
  overrides: Partial<CompanionDictionariesApi> = {},
): CompanionDictionariesApi {
  return apiWith({
    getOverview: async () => overviewWith(lookupInstalled),
    refresh: async () => overviewWith(lookupInstalled),
    lookUp: async (_token, word) => lookupResponseFor(word),
    suggest: async (_token, prefix) =>
      lookupSuggestions[prefix.trim().toLowerCase()] ?? [],
    ...overrides,
  });
}

function lookupSpyApi(overrides: Partial<CompanionDictionariesApi> = {}) {
  return spyOf(lookupApiWith(overrides));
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
      options: ["lookup", "installed", "available"],
    },
    initialLookupQuery: { control: false },
    initialLookupWord: { control: false },
    initialLookupDictionaryId: { control: false },
    initialLookupTrail: { control: false },
    initialLookupTrailIndex: { control: false },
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

function refreshAfterUploadFailsFixture() {
  let overviewCalls = 0;
  const api = spyApi({
    getOverview: async () => {
      overviewCalls += 1;
      if (overviewCalls === 2) throw new Error("device is busy");
      return overviewWith();
    },
  });
  return {
    api,
    reset: () => {
      overviewCalls = 0;
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.listAvailable.mockClear();
    },
  };
}

const refreshAfterUploadFails = refreshAfterUploadFailsFixture();

function uploadApiWith(): CompanionUploadApi {
  return {
    start: async () => ({ refusal: null, upload: "u1", maxPartBytes: 4 }),
    sendPart: async () => undefined,
    finish: async () => ({ refusal: null, dictionary: "manual-spanish" }),
    cancel: async () => undefined,
  };
}

export const RefreshAfterUploadFails: Story = {
  args: {
    api: refreshAfterUploadFails.api,
    uploadApi: uploadApiWith(),
  },
  beforeEach: refreshAfterUploadFails.reset,
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const open = await canvas.findByRole("button", {
      name: "Add your own dictionary",
    });
    await userEvent.click(open);
    const dialog = await inDialog();
    const input = dialog.getByLabelText(
      "Choose dictionary files",
    ) as HTMLInputElement;
    await userEvent.upload(input, new File([new Uint8Array(8)], "spanish.zip"));
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText("Dictionary added");
    await waitFor(() => expect(args.api.getOverview).toHaveBeenCalledTimes(2));
    await userEvent.click(dialog.getByRole("button", { name: "Done" }));
    await canvas.findByText("Could not check the Dictionary sources.");
    await expect(canvas.getByText("device is busy")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(args.api.refresh).toHaveBeenCalledTimes(2));
    await waitFor(() =>
      expect(
        canvas.queryByText("Could not check the Dictionary sources."),
      ).not.toBeInTheDocument(),
    );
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

function lookupDefinition(canvasElement: HTMLElement): HTMLElement {
  const groups = within(canvasElement).getAllByRole("group", {
    name: /Definition words/,
  });
  const first = groups[0];
  if (!first) throw new Error("definition not found");
  return first;
}

function wordNode(definition: HTMLElement, word: string): HTMLElement {
  const node = Array.from(
    definition.querySelectorAll<HTMLElement>("[data-lookup-word]"),
  ).find((item) => item.textContent === word);
  if (!node) throw new Error(`word ${word} not found`);
  return node;
}

async function focusDefinition(
  canvasElement: HTMLElement,
): Promise<HTMLElement> {
  const definition = lookupDefinition(canvasElement);
  for (let step = 0; step < 30; step += 1) {
    if (document.activeElement === definition) return definition;
    await userEvent.tab();
  }
  if (document.activeElement !== definition) {
    throw new Error("definition did not receive focus");
  }
  return definition;
}

async function moveToWord(definition: HTMLElement, word: string) {
  const words = Array.from(
    definition.querySelectorAll<HTMLElement>("[data-lookup-word]"),
  );
  const index = words.findIndex((node) => node.textContent === word);
  if (index < 0) throw new Error(`word ${word} not found`);
  for (let step = 0; step < index; step += 1) {
    await userEvent.keyboard("{ArrowRight}");
  }
}

function lookupCallSignals(spy: unknown): unknown[][] {
  return (spy as { mock: { calls: unknown[][] } }).mock.calls;
}

function emptyLookupApi() {
  const overview = overviewWith([], [], healthySources);
  return lookupSpyApi({
    getOverview: async () => overview,
    refresh: async () => overview,
  });
}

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

export const HoverPreview: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const courseWord = wordNode(definition, "course");
    await userEvent.hover(courseWord);
    const dialog = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    await within(dialog).findByRole("heading", { name: "course" });
    await within(dialog).findByText(/English.*\+1 more dictionary/);
    fireEvent.mouseOut(courseWord, { relatedTarget: dialog });
    fireEvent.mouseOver(dialog, { relatedTarget: courseWord });
    await new Promise<void>((resolve) => window.setTimeout(resolve, 220));
    await expect(
      screen.getByRole("dialog", { name: "Preview course" }),
    ).toBeVisible();
  },
};

export const PreviewSimilar: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    await userEvent.hover(wordNode(definition, "runs"));
    const dialog = await screen.findByRole("dialog", {
      name: "Preview runs",
    });
    await within(dialog).findByText("No entry for “runs”");
    await expect(within(dialog).getByText("Similar:")).toBeVisible();
    await expect(
      within(dialog).getByRole("button", { name: "run" }),
    ).toBeVisible();
  },
};

export const OpenFromPreview: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    await userEvent.hover(wordNode(definition, "course"));
    const dialog = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    await within(dialog).findByRole("heading", { name: "course" });
    await userEvent.click(dialog);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "course" })).toHaveLength(
        2,
      ),
    );
    const calls = lookupCallSignals(args.api.lookUp);
    expect(calls.filter((call) => call[1] === "course")).toHaveLength(1);
  },
};

export const PassingOver: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    await userEvent.hover(wordNode(definition, "course"));
    await userEvent.hover(wordNode(definition, "water"));
    const runsWord = wordNode(definition, "runs");
    await userEvent.hover(runsWord);
    fireEvent.mouseOut(runsWord, {
      relatedTarget: canvas.getByRole("heading", {
        name: "Dictionaries",
        level: 1,
      }),
    });
    await new Promise<void>((resolve) => window.setTimeout(resolve, 400));
    expect(screen.queryByRole("dialog")).toBeNull();
    const calls = lookupCallSignals(args.api.lookUp);
    expect(calls.filter((call) => call[1] !== "running")).toHaveLength(0);
  },
};

export const PreviewSelection: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const start = wordNode(definition, "moving");
    const end = wordNode(definition, "course");
    const range = document.createRange();
    range.setStart(start, 0);
    range.setEnd(end, end.childNodes.length);
    const selection = window.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);
    expect(selection?.toString().trim()).not.toBe("");
    await userEvent.hover(wordNode(definition, "course"));
    await new Promise<void>((resolve) => window.setTimeout(resolve, 400));
    expect(screen.queryByRole("dialog")).toBeNull();
    selection?.removeAllRanges();
  },
};

export const PreviewKeyboard: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = await focusDefinition(canvasElement);
    await moveToWord(definition, "course");
    await userEvent.keyboard("{Enter}");
    const dialog = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    await expect(dialog).toBeVisible();
  },
};

export const KeyboardEntry: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = await focusDefinition(canvasElement);
    await moveToWord(definition, "course");
    await userEvent.keyboard("{Enter}");
    await screen.findByRole("dialog", { name: "Preview course" });
    await userEvent.keyboard("{Enter}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "course" })).toHaveLength(
        2,
      ),
    );
  },
};

export const AbortedPreview: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi({
      lookUp: (_token, word, _dictionary, signal) => {
        if (word.trim().toLowerCase() !== "course") {
          return Promise.resolve(lookupResponseFor(word));
        }
        return new Promise<LookUpResponse>((_resolve, reject) => {
          const error = Object.assign(
            new Error("Companion request was aborted"),
            {
              name: "AbortError",
            },
          );
          if (signal?.aborted) {
            reject(error);
            return;
          }
          signal?.addEventListener("abort", () => reject(error));
        });
      },
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const courseWord = wordNode(definition, "course");
    await userEvent.hover(courseWord);
    const dialog = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    const calls = lookupCallSignals(args.api.lookUp);
    const courseCall = calls.find((call) => call[1] === "course");
    const signal = courseCall?.[3] as AbortSignal | undefined;
    expect(signal).toBeDefined();
    await expect(dialog).toHaveTextContent("Looking up…");
    fireEvent.mouseOut(courseWord, {
      relatedTarget: canvas.getByRole("heading", {
        name: "Dictionaries",
        level: 1,
      }),
    });
    await waitFor(() => expect(signal?.aborted).toBe(true));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  },
};

export const TouchPreview: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const water = wordNode(definition, "water");
    fireEvent.pointerDown(water, { pointerType: "touch" });
    fireEvent.click(water);
    const dialog = await screen.findByRole("dialog", {
      name: "Preview water",
    });
    await within(dialog).findByRole("heading", { name: "water" });
    await expect(
      within(dialog).getByRole("button", { name: "Close preview" }),
    ).toBeVisible();
    await expect(within(dialog).getByText("Open entry")).toBeVisible();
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

export const PreviewProblemNotCached: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi({
      lookUp: async (_token, word) => {
        const response = lookupResponseFor(word);
        if (word.trim() !== "course") return response;
        return {
          ...response,
          dictionaries: response.dictionaries.map((match) =>
            match.dictionary === "reader-fr"
              ? { ...match, problem: "indexing" as const }
              : match,
          ),
        };
      },
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const courseWord = wordNode(definition, "course");
    await userEvent.hover(courseWord);
    const first = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    await within(first).findByRole("heading", { name: "course" });
    fireEvent.mouseOut(courseWord, {
      relatedTarget: canvas.getByRole("heading", {
        name: "Dictionaries",
        level: 1,
      }),
    });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await userEvent.hover(wordNode(definition, "water"));
    await userEvent.hover(courseWord);
    await screen.findByRole("dialog", { name: "Preview course" });
    await waitFor(() => {
      const calls = lookupCallSignals(args.api.lookUp);
      expect(calls.filter((call) => call[1] === "course")).toHaveLength(2);
    });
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

function previewDuringInstallFixture() {
  let overviewCalls = 0;
  let courseCalls = 0;
  let resolveHeld: ((response: LookUpResponse) => void) | null = null;
  const initial = overviewWith([
    { ...lookupEnglishInstalled, indexing: { indexed: 1, total: 2 } },
  ]);
  const updated = overviewWith([lookupEnglishInstalled]);
  const api = lookupSpyApi({
    getOverview: async () => {
      overviewCalls += 1;
      return overviewCalls === 1 ? initial : updated;
    },
    refresh: async () => initial,
    lookUp: async (_token, word) => {
      if (word.trim() !== "course") return lookupResponseFor(word);
      courseCalls += 1;
      if (courseCalls === 1) {
        const deferred = Promise.withResolvers<LookUpResponse>();
        resolveHeld = deferred.resolve;
        return deferred.promise;
      }
      return lookupResponseFor(word);
    },
  });
  return {
    api,
    courseCalls: () => courseCalls,
    resolveCourse: () => resolveHeld,
    reset: () => {
      overviewCalls = 0;
      courseCalls = 0;
      resolveHeld = null;
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.lookUp.mockClear();
      api.suggest.mockClear();
    },
  };
}

const previewDuringInstall = previewDuringInstallFixture();

export const PreviewDuringInstall: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: previewDuringInstall.api,
  },
  beforeEach: previewDuringInstall.reset,
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        1,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    const courseWord = wordNode(definition, "course");
    await userEvent.hover(courseWord);
    const dialog = await screen.findByRole("dialog", {
      name: "Preview course",
    });
    await waitFor(() => expect(previewDuringInstall.courseCalls()).toBe(1));
    await waitFor(
      () => {
        const calls = lookupCallSignals(args.api.lookUp);
        expect(calls.filter((call) => call[1] === "running")).toHaveLength(2);
      },
      { timeout: 4000 },
    );
    const resolve = previewDuringInstall.resolveCourse();
    if (!resolve) throw new Error("preview response was not held");
    resolve(lookupResponseFor("course"));
    await within(dialog).findByRole("heading", { name: "course" });
    await within(dialog).findByText(/The path or direction/);
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const currentDefinition = lookupDefinition(canvasElement);
    await userEvent.hover(wordNode(currentDefinition, "water"));
    await userEvent.hover(wordNode(currentDefinition, "course"));
    await waitFor(() => expect(previewDuringInstall.courseCalls()).toBe(2), {
      timeout: 3000,
    });
  },
};

export const PhoneTouchPreview: Story = {
  ...TouchPreview,
  args: { ...TouchPreview.args, frame: "phone" },
};

export const PreviewScrollCloses: Story = {
  args: {
    initialTab: "lookup",
    initialLookupQuery: "running",
    initialLookupWord: "running",
    api: lookupSpyApi(),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() =>
      expect(canvas.getAllByRole("heading", { name: "running" })).toHaveLength(
        2,
      ),
    );
    const definition = lookupDefinition(canvasElement);
    await userEvent.hover(wordNode(definition, "course"));
    await screen.findByRole("dialog", { name: "Preview course" });
    await new Promise<void>((resolve) => window.setTimeout(resolve, 50));
    window.dispatchEvent(new Event("scroll"));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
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
