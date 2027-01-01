import type { Decorator, Meta } from "@storybook/nextjs-vite";
import { type ComponentProps, useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { fn, userEvent, within } from "storybook/test";
import type {
  AvailableDictionary,
  DictionaryInstall,
  DictionariesOverview,
  InstalledDictionary,
} from "@/lib/companion";
import type { LookUpResponse } from "@/lib/companion-dictionary-lookup";
import type {
  CompanionPurchasesApi,
  PendingPurchase,
  PendingRestore,
  PurchasedDictionary,
  Purchases,
} from "@/lib/companion-reader-dict";
import { inDialog } from "@/lib/story-test";
import { CompanionDictionaries, type CompanionDictionariesApi } from "./index";

type Frame = "phone" | "desktop";

type PurchasesFixture = CompanionPurchasesApi & {
  markPaid: (id: string) => void;
  markExpired: (id: string) => void;
  markRefunded: (id: string) => void;
  markRejected: () => void;
  markRestoreFound: (id: string | string[]) => void;
  markRestoreExpired: () => void;
  /** Puts the purchases and call counts back to how the fixture started. */
  reset: () => void;
};

export type Args = Omit<
  ComponentProps<typeof CompanionDictionaries>,
  "api" | "purchasesApi"
> & {
  frame: Frame;
  api: CompanionDictionariesApi;
  purchasesApi: PurchasesFixture;
};

const now = Date.now();
export const ago = (minutes: number) =>
  new Date(now - minutes * 60_000).toISOString();
export const mb = (value: number) => Math.round(value * 1024 * 1024);
const READER_SITE = "https://www.reader-dict.com/";
export const LICENCE = "CC BY-SA 4.0";
export const PURCHASE_CODE = "WDJB-MJHT";
export const PURCHASE_URL = "https://www.reader-dict.com/device/WDJB-MJHT";
export const NEW_PURCHASE_CODE = "BKTN-QXRV";
export const NEW_PURCHASE_URL = `https://www.reader-dict.com/device/${NEW_PURCHASE_CODE}`;
export const RESTORE_CODE = "RSTD-K7PQ";
export const NEW_RESTORE_CODE = "RSTD-W3XN";
export const PURCHASE_ORDER = "RD-3101";
const inMinutes = (minutes: number) =>
  new Date(Date.now() + minutes * 60_000).toISOString();

export function connectError(message: string, code: string) {
  return Object.assign(new Error(message), { code });
}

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
    website: `${READER_SITE}get/${fromLanguage || "all"}/${overrides.toLanguage ?? fromLanguage}`,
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

export const paidEsFr = readerEntry("reader-dict-paid:es-fr", "es", {
  source: "readerDictPaid",
  toLanguage: "fr",
  kind: "bilingual",
  headwords: 84_000,
  version: "2025.01",
  released: "2025-01-10T00:00:00Z",
  price: { cents: 499, currency: "EUR" },
});
const paidFrEs = readerEntry("reader-dict-paid:fr-es", "fr", {
  source: "readerDictPaid",
  toLanguage: "es",
  kind: "bilingual",
  headwords: 84_000,
  version: "2025.01",
  released: "2025-01-10T00:00:00Z",
  price: { cents: 499, currency: "EUR" },
});
const paidAllFr = readerEntry("reader-dict-paid:all-fr", "", {
  source: "readerDictPaid",
  toLanguage: "fr",
  kind: "universal",
  headwords: 310_000,
  version: "2025.01",
  released: "2025-01-10T00:00:00Z",
  price: { cents: 1999, currency: "EUR" },
});
const paidDeEn = readerEntry("reader-dict-paid:de-en", "de", {
  source: "readerDictPaid",
  toLanguage: "en",
  kind: "bilingual",
  headwords: 118_000,
  version: "2025.01",
  released: "2025-01-10T00:00:00Z",
});

const paidEntries: AvailableDictionary[] = [
  paidEsFr,
  paidFrEs,
  paidAllFr,
  paidDeEn,
];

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

export const entries: AvailableDictionary[] = [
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
  ...paidEntries,
];

export const AVAILABLE_COUNT = entries.length;
export const AVAILABLE_TAB = `Available ${AVAILABLE_COUNT}`;
export const PAGE_SIZE = 20;
export const SHOW_MORE_STEP = Math.min(PAGE_SIZE, AVAILABLE_COUNT - PAGE_SIZE);

export const frenchInstalled: InstalledDictionary = {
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
  fileDate: "2026-11-20T00:00:00Z",
  availableFileDate: "",
  updateAvailable: false,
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
  fileDate: "2026-06-18T00:00:00Z",
  availableFileDate: "2026-12-11T00:00:00Z",
  updateAvailable: true,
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
  fileDate: "",
  availableFileDate: "",
  updateAvailable: false,
  sizeBytes: mb(18.7),
  etymologies: false,
  indexing: null,
  kind: "unspecified",
};

export const paidInstalled: InstalledDictionary = {
  id: "reader-dict-paid:fr-es",
  source: "readerDictPaid",
  label: "",
  fromLanguage: "fr",
  toLanguage: "es",
  version: "2025.01",
  availableVersion: "",
  fileDate: "2026-11-02T00:00:00Z",
  availableFileDate: "",
  updateAvailable: false,
  sizeBytes: mb(12.4),
  etymologies: false,
  indexing: null,
  kind: "bilingual",
};

export const improvedInstalled: InstalledDictionary = {
  ...paidInstalled,
  id: "reader-dict-paid:es-fr",
  fromLanguage: "es",
  toLanguage: "fr",
  version: "2025.01",
  availableVersion: "2025.01",
  updateAvailable: true,
};

export const healthySources = [
  {
    source: "readerDictMonolingual" as const,
    checked: ago(5),
    failed: false,
  },
  {
    source: "readerDictPaid" as const,
    checked: ago(5),
    failed: false,
  },
];

export function overviewWith(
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

export const downloading: DictionaryInstall = {
  id: "reader-fr",
  phase: "downloading",
  etymologies: false,
  downloadedBytes: mb(1.8),
  totalBytes: mb(3.8),
  failure: "unspecified",
};

export const queued: DictionaryInstall = {
  id: "reader-it",
  phase: "queued",
  etymologies: true,
  downloadedBytes: 0,
  totalBytes: 0,
  failure: "unspecified",
};

export const failed: DictionaryInstall = {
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
      if (id === "reader-dict-paid:es-fr") {
        return [
          { etymologies: false, downloadBytes: mb(18.2) },
          { etymologies: true, downloadBytes: mb(24.6) },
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
    refresh: fn((token: string, onlyIfDue: boolean) =>
      api.refresh(token, onlyIfDue),
    ),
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

export function spyApi(overrides: Partial<CompanionDictionariesApi> = {}) {
  return spyOf(apiWith(overrides));
}

export function fixedOverviewApi(overview: DictionariesOverview) {
  return spyApi({
    getOverview: async () => overview,
    refresh: async () => overview,
  });
}

export function overviewApi(...installs: DictionaryInstall[]) {
  return fixedOverviewApi(overviewWith(undefined, installs));
}

export const purchasedEsFr: PurchasedDictionary = {
  id: "reader-dict-paid:es-fr",
  status: "active",
  order: PURCHASE_ORDER,
  fromLanguage: "es",
  toLanguage: "fr",
  kind: "bilingual",
};

export const purchasedFrEs: PurchasedDictionary = {
  id: "reader-dict-paid:fr-es",
  status: "active",
  order: "RD-3102",
  fromLanguage: "fr",
  toLanguage: "es",
  kind: "bilingual",
};

export const bundledFrench: PurchasedDictionary = {
  id: "reader-fr",
  status: "active",
  order: PURCHASE_ORDER,
  fromLanguage: "fr",
  toLanguage: "fr",
  kind: "monolingual",
};

export const refundedAllFr: PurchasedDictionary = {
  id: "reader-dict-paid:all-fr",
  status: "revoked",
  order: "RD-3103",
  fromLanguage: "",
  toLanguage: "fr",
  kind: "universal",
};

export const pendingEsFr: PendingPurchase = {
  id: "reader-dict-paid:es-fr",
  code: PURCHASE_CODE,
  url: PURCHASE_URL,
  expires: inMinutes(30),
  fromLanguage: "es",
  toLanguage: "fr",
  kind: "bilingual",
};

type PurchasesFixtureOptions = {
  dictionaries?: PurchasedDictionary[];
  pending?: PendingPurchase[];
  restore?: PendingRestore | null;
  licenseRejected?: boolean;
  purchaseUrl?: string;
};

export function purchasesApiWith(
  overrides: Partial<CompanionPurchasesApi> = {},
  options: PurchasesFixtureOptions = {},
): PurchasesFixture {
  const initialState = (): Purchases => ({
    dictionaries: options.dictionaries ?? [],
    pending: options.pending ?? [],
    restore: options.restore ?? null,
    licenseRejected: options.licenseRejected ?? false,
  });
  let restoreCalls = 0;
  let purchaseCalls = 0;
  let state = initialState();

  const snapshot = (): Purchases => ({
    dictionaries: state.dictionaries.map((item) => ({ ...item })),
    pending: state.pending.map((item) => ({ ...item })),
    restore: state.restore ? { ...state.restore } : null,
    licenseRejected: state.licenseRejected,
  });

  function purchasedFor(
    id: string,
    pending?: PendingPurchase,
  ): PurchasedDictionary {
    const entry = entries.find((item) => item.id === id);
    return {
      id,
      status: "active",
      order: PURCHASE_ORDER,
      fromLanguage: pending?.fromLanguage ?? entry?.fromLanguage ?? "",
      toLanguage: pending?.toLanguage ?? entry?.toLanguage ?? "",
      kind: pending?.kind ?? entry?.kind ?? "bilingual",
    };
  }

  const api = {
    getPurchases: fn(async () => snapshot()),
    startPurchase: fn(async (_token: string, id: string, _locale: string) => {
      const entry = entries.find((item) => item.id === id);
      purchaseCalls += 1;
      const first = purchaseCalls === 1;
      const pending: PendingPurchase = {
        id,
        code: first ? PURCHASE_CODE : NEW_PURCHASE_CODE,
        url: options.purchaseUrl ?? (first ? PURCHASE_URL : NEW_PURCHASE_URL),
        expires: inMinutes(30),
        fromLanguage: entry?.fromLanguage ?? "",
        toLanguage: entry?.toLanguage ?? "",
        kind: entry?.kind ?? "bilingual",
      };
      state = {
        ...state,
        pending: [...state.pending.filter((item) => item.id !== id), pending],
      };
      return snapshot();
    }),
    startRestore: fn(async (_token: string) => {
      restoreCalls += 1;
      const code =
        restoreCalls === 1 && !options.restore
          ? RESTORE_CODE
          : NEW_RESTORE_CODE;
      state = {
        ...state,
        restore: {
          code,
          expires: inMinutes(30),
        },
        licenseRejected: false,
      };
      return snapshot();
    }),
    removePurchase: fn(async (_token: string, id: string) => {
      const target = state.dictionaries.find(
        (item) => item.id === id && item.status === "needsRestore",
      );
      if (!target) throw connectError("purchase not found", "not_found");
      state = {
        ...state,
        dictionaries: state.dictionaries.filter(
          (item) => !(item.id === id && item.status === "needsRestore"),
        ),
      };
      return snapshot();
    }),
  };

  return {
    ...api,
    ...overrides,
    markPaid(id) {
      const pending = state.pending.find((item) => item.id === id);
      state = {
        ...state,
        pending: state.pending.filter((item) => item.id !== id),
        dictionaries: [
          ...state.dictionaries.filter((item) => item.id !== id),
          purchasedFor(id, pending),
        ],
      };
    },
    markExpired(id) {
      state = {
        ...state,
        pending: state.pending.filter((item) => item.id !== id),
      };
    },
    markRefunded(id) {
      const existing = state.dictionaries.find((item) => item.id === id);
      const refunded = {
        ...(existing ?? purchasedFor(id)),
        status: "revoked" as const,
      };
      state = {
        ...state,
        dictionaries: [
          ...state.dictionaries.filter((item) => item.id !== id),
          refunded,
        ],
      };
    },
    markRejected() {
      state = {
        ...state,
        pending: [],
        restore: null,
        licenseRejected: true,
        dictionaries: state.dictionaries.map((item) =>
          item.status === "active" || item.status === "unspecified"
            ? { ...item, status: "needsRestore" as const }
            : item,
        ),
      };
    },
    markRestoreFound(ids) {
      const found = Array.isArray(ids) ? ids : [ids];
      const restored = found.map((id) => {
        const existing = state.dictionaries.find((item) => item.id === id);
        return existing
          ? { ...existing, status: "active" as const }
          : purchasedFor(id);
      });
      state = {
        ...state,
        restore: null,
        licenseRejected: false,
        dictionaries: [
          ...state.dictionaries.filter((item) => !found.includes(item.id)),
          ...restored,
        ],
      };
    },
    markRestoreExpired() {
      state = { ...state, restore: null };
    },
    reset() {
      restoreCalls = 0;
      purchaseCalls = 0;
      state = initialState();
    },
  };
}

export const lookupEnglishInstalled: InstalledDictionary = {
  id: "reader-en",
  source: "readerDictMonolingual",
  label: "English",
  fromLanguage: "en",
  toLanguage: "en",
  version: "2025.01",
  availableVersion: "",
  fileDate: "",
  availableFileDate: "",
  updateAvailable: false,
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
  fileDate: "",
  availableFileDate: "",
  updateAvailable: false,
  sizeBytes: mb(2.1),
  etymologies: false,
  indexing: null,
  kind: "unspecified",
};

export const lookupInstalled: InstalledDictionary[] = [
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

export const realSwedishInstalled: InstalledDictionary = {
  id: "reader-sv",
  source: "readerDictMonolingual",
  label: "Swedish",
  fromLanguage: "sv",
  toLanguage: "sv",
  version: "2024.06",
  availableVersion: "",
  fileDate: "",
  availableFileDate: "",
  updateAvailable: false,
  sizeBytes: mb(72.4),
  etymologies: false,
  indexing: null,
  kind: "monolingual",
};

export const realEsperantoInstalled: InstalledDictionary = {
  id: "reader-eo",
  source: "readerDictMonolingual",
  label: "Esperanto",
  fromLanguage: "eo",
  toLanguage: "eo",
  version: "2024.06",
  availableVersion: "",
  fileDate: "",
  availableFileDate: "",
  updateAvailable: false,
  sizeBytes: mb(41.2),
  etymologies: false,
  indexing: null,
  kind: "monolingual",
};

export const realEntryBodies: Record<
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

export function lookupResponseFor(word: string): LookUpResponse {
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

export const lookupProblemsResponse: LookUpResponse = {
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

export function lookupSpyApi(
  overrides: Partial<CompanionDictionariesApi> = {},
) {
  return spyOf(lookupApiWith(overrides));
}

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

/** What every story file of the page shares; each one adds its own title. */
export const pageMeta = {
  component: CompanionDictionaries,
  decorators: [withFrame],
  render: ({ frame, ...props }) => (
    <CompanionDictionaries key={frame} {...props} />
  ),
  args: {
    frame: "desktop",
    token: "123456",
    api: apiWith({}),
    purchasesApi: purchasesApiWith(),
  },
  beforeEach: ({ args }) => {
    args.purchasesApi.reset();
  },
  argTypes: {
    frame: { control: "inline-radio", options: ["phone", "desktop"] },
    api: { control: false },
    purchasesApi: { control: false },
    initialTab: {
      control: "inline-radio",
      options: ["lookup", "installed", "purchased", "available"],
    },
    initialFrom: { control: false },
    initialTo: { control: false },
    initialLookupQuery: { control: false },
    initialLookupWord: { control: false },
    initialLookupDictionaryId: { control: false },
    initialLookupTrail: { control: false },
    initialLookupTrailIndex: { control: false },
  },
} satisfies Meta<Args>;

export function progress(canvasElement: HTMLElement) {
  const heading = within(canvasElement).getByRole("heading", {
    name: "In progress",
  });
  const section = heading.closest("section");
  if (!section) throw new Error("progress section not found");
  return within(section);
}

export function installedRow(canvasElement: HTMLElement, name: string) {
  const button = within(canvasElement).getByRole("button", { name });
  const row = button.closest("tr, li") as HTMLElement | null;
  if (!row) throw new Error(`installed row ${name} not found`);
  return within(row);
}

export async function openInstalledDialog(
  canvasElement: HTMLElement,
  name: string,
  action: string,
) {
  await userEvent.click(
    installedRow(canvasElement, name).getByRole("button", { name: action }),
  );
}

export function availableRow(canvasElement: HTMLElement, name: string) {
  const button = within(canvasElement).getByRole("button", { name });
  const row = button.closest("tr, li") as HTMLElement | null;
  if (!row) throw new Error(`available row ${name} not found`);
  return within(row);
}

export async function openBuy(canvasElement: HTMLElement, name: string) {
  await userEvent.click(
    availableRow(canvasElement, name).getByRole("button", { name: "Buy" }),
  );
  const dialog = await inDialog();
  await dialog.findByRole("heading", { name: `Buy ${name}` });
  await userEvent.click(
    dialog.getByRole("button", { name: "Continue to payment" }),
  );
  return dialog;
}

export function StoryControls({
  controls,
}: {
  controls: Array<{ label: string; run: () => void }>;
}) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    if (
      typeof element.showPopover === "function" &&
      !element.matches(":popover-open")
    ) {
      element.showPopover();
    }
    const stop = (event: Event) => event.stopPropagation();
    element.addEventListener("pointerdown", stop);
    element.addEventListener("mousedown", stop);
    return () => {
      element.removeEventListener("pointerdown", stop);
      element.removeEventListener("mousedown", stop);
      if (element.matches(":popover-open")) element.hidePopover();
    };
  }, []);

  if (typeof document === "undefined") return null;

  return createPortal(
    <div
      className="inset-auto right-4 bottom-4 m-0 flex max-w-[calc(100vw-2rem)] flex-wrap gap-3 rounded-lg border border-kumo-line bg-kumo-base p-3 text-xs text-kumo-subtle shadow"
      onClick={(event) => event.stopPropagation()}
      onPointerDown={(event) => event.stopPropagation()}
      popover="manual"
      ref={ref}
    >
      {controls.map((control) => (
        <button
          className="underline"
          key={control.label}
          onClick={() => {
            control.run();
            document.dispatchEvent(new Event("visibilitychange"));
          }}
          type="button"
        >
          {control.label}
        </button>
      ))}
    </div>,
    document.body,
  );
}

export function storyWithControls(
  controls: (
    purchases: PurchasesFixture,
  ) => Array<{ label: string; run: () => void }>,
) {
  return ({ frame, ...props }: Args) => (
    <>
      <CompanionDictionaries key={frame} {...props} />
      <StoryControls controls={controls(props.purchasesApi)} />
    </>
  );
}

export function lookupDefinition(canvasElement: HTMLElement): HTMLElement {
  const groups = within(canvasElement).getAllByRole("group", {
    name: /Definition words/,
  });
  const first = groups[0];
  if (!first) throw new Error("definition not found");
  return first;
}

export function wordNode(definition: HTMLElement, word: string): HTMLElement {
  const node = Array.from(
    definition.querySelectorAll<HTMLElement>("[data-lookup-word]"),
  ).find((item) => item.textContent === word);
  if (!node) throw new Error(`word ${word} not found`);
  return node;
}

export async function focusDefinition(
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

export async function moveToWord(definition: HTMLElement, word: string) {
  const words = Array.from(
    definition.querySelectorAll<HTMLElement>("[data-lookup-word]"),
  );
  const index = words.findIndex((node) => node.textContent === word);
  if (index < 0) throw new Error(`word ${word} not found`);
  for (let step = 0; step < index; step += 1) {
    await userEvent.keyboard("{ArrowRight}");
  }
}

export function lookupCallSignals(spy: unknown): unknown[][] {
  return (spy as { mock: { calls: unknown[][] } }).mock.calls;
}

export function emptyLookupApi() {
  const overview = overviewWith([], [], healthySources);
  return lookupSpyApi({
    getOverview: async () => overview,
    refresh: async () => overview,
  });
}
