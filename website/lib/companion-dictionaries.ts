import type {
  AvailableDictionary,
  DictionaryKind,
  DictionarySource,
  InstalledDictionary,
} from "@/lib/companion";
import { languageNames } from "../i18n/language-names.generated.ts";

/** Sources that offer a catalogue; a Manually added dictionary has none. */
export const CATALOGUE_SOURCES: readonly DictionarySource[] = [
  "readerDictMonolingual",
  "readerDictPaid",
];

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}

export function formatCount(count: number, locale: string): string {
  return new Intl.NumberFormat(locale).format(count);
}

export function formatDate(iso: string, locale: string): string {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return new Intl.DateTimeFormat(locale, {
    day: "numeric",
    month: "short",
    year: "numeric",
    timeZone: "UTC",
  }).format(date);
}

/**
 * Formats a `YYYY-MM-DD` dictionary version as that calendar day; any other
 * version is returned unchanged.
 */
export function formatDataVersion(version: string, locale: string): string {
  return /^\d{4}-\d{2}-\d{2}$/.test(version)
    ? formatDate(version, locale)
    : version;
}

/** "5 minutes ago", "3 days ago", or "now" for a freshly checked source. */
export function formatAge(
  iso: string,
  locale: string,
  now = Date.now(),
): string {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const elapsed = now - date.getTime();
  const relative = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const minutes = Math.round(elapsed / 60_000);
  if (Math.abs(minutes) < 1) return relative.format(0, "second");
  if (Math.abs(minutes) < 60) return relative.format(-minutes, "minute");
  const hours = Math.round(elapsed / 3_600_000);
  if (Math.abs(hours) < 24) return relative.format(-hours, "hour");
  return relative.format(-Math.round(elapsed / 86_400_000), "day");
}

type LocaleNames = { lookup: Intl.DisplayNames; names: Map<string, string> };

const namesByLocale = new Map<string, LocaleNames>();

function localeNames(locale: string): LocaleNames {
  let names = namesByLocale.get(locale);
  if (!names) {
    names = {
      lookup: new Intl.DisplayNames([locale], {
        type: "language",
        fallback: "none",
      }),
      names: new Map(),
    };
    namesByLocale.set(locale, names);
  }
  return names;
}

/**
 * Language name in the page locale, falling back to the BCP 47 code. Chromium
 * cannot name rarer languages such as Tibetan, so those come from the names
 * generated with the site. Names are kept, because creating
 * `Intl.DisplayNames` is slow and the catalogue asks for thousands of them.
 */
export function languageName(code: string, locale: string): string {
  if (!code) return "";
  try {
    const { lookup, names } = localeNames(locale);
    let name = names.get(code);
    if (name === undefined) {
      name = lookup.of(code) ?? languageNames[locale]?.[code] ?? code;
      names.set(code, name);
    }
    return name;
  } catch {
    return code;
  }
}

/**
 * A dictionary is named by its language in the page locale and, when known and
 * different, its native name.
 */
export function languageLabel(code: string, locale: string): string {
  if (!code) return "";
  const translated = languageName(code, locale);
  const native = languageName(code, code);
  return native !== code && translated.toLowerCase() !== native.toLowerCase()
    ? `${translated} · ${native}`
    : translated;
}

export type NamedDictionary = {
  kind: DictionaryKind;
  fromLanguage: string;
  toLanguage: string;
};

/**
 * "French · français", "Spanish → French", "Universal → French"; `universal`
 * is the translated word. Empty when the languages are unknown.
 */
export function dictionaryName(
  dictionary: NamedDictionary,
  locale: string,
  universal: string,
): string {
  const { kind, fromLanguage, toLanguage } = dictionary;
  if (kind === "monolingual") {
    return languageLabel(fromLanguage, locale);
  }
  if (kind === "universal") {
    if (!toLanguage) return "";
    return `${universal} → ${languageName(toLanguage, locale)}`;
  }
  if (kind === "bilingual") {
    if (!fromLanguage || !toLanguage) return "";
    return `${languageName(fromLanguage, locale)} → ${languageName(toLanguage, locale)}`;
  }
  if (fromLanguage && toLanguage) {
    return `${languageName(fromLanguage, locale)} → ${languageName(toLanguage, locale)}`;
  }
  if (toLanguage) {
    return `${universal} → ${languageName(toLanguage, locale)}`;
  }
  return languageLabel(fromLanguage, locale);
}

export function availableName(
  entry: AvailableDictionary,
  locale: string,
  universal: string,
): string {
  return dictionaryName(entry, locale, universal) || entry.id;
}

/** A Manually added dictionary keeps the name it has on the e-reader. */
export function installedName(
  dictionary: InstalledDictionary,
  locale: string,
  universal: string,
): string {
  const name =
    dictionary.source === "manual"
      ? ""
      : dictionaryName(dictionary, locale, universal);
  return name || dictionary.label || dictionary.id;
}

export function normalizeSearch(value: string): string {
  return value
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .trim();
}

/**
 * Search matches translated and native names, the word for Universal, and the
 * language codes.
 */
export function availableSearchText(
  entry: AvailableDictionary,
  locale: string,
  universal: string,
): string {
  const from = entry.fromLanguage;
  const to = entry.toLanguage;
  const native = entry.kind === "monolingual" ? languageName(from, from) : "";
  return normalizeSearch(
    [
      availableName(entry, locale, universal),
      entry.kind === "universal" ? universal : languageName(from, locale),
      languageName(to, locale),
      native,
      from,
      to,
    ].join(" "),
  );
}

export function languageCode(code: string): string {
  return code.trim().toLowerCase().split("-")[0] ?? "";
}

function matchesFrom(entry: AvailableDictionary, from: string | null): boolean {
  if (!from) return true;
  if (entry.kind === "universal") return true;
  return languageCode(entry.fromLanguage) === languageCode(from);
}

function matchesTo(entry: AvailableDictionary, to: string | null): boolean {
  if (!to) return true;
  return languageCode(entry.toLanguage) === languageCode(to);
}

function sortByDisplayedName(codes: string[], locale: string): string[] {
  return codes.sort((left, right) =>
    languageName(left, locale).localeCompare(
      languageName(right, locale),
      locale,
    ),
  );
}

/** Language codes a dictionary can translate from, excluding Universal. */
export function fromOptions(
  entries: AvailableDictionary[],
  locale: string,
): string[] {
  const byCode = new Map<string, string>();
  for (const entry of entries) {
    if (entry.kind === "universal" || !entry.fromLanguage) continue;
    const key = languageCode(entry.fromLanguage);
    if (!byCode.has(key)) byCode.set(key, entry.fromLanguage);
  }
  return sortByDisplayedName([...byCode.values()], locale);
}

/** Definition language codes offered by the catalogue. */
export function toOptions(
  entries: AvailableDictionary[],
  locale: string,
): string[] {
  const byCode = new Map<string, string>();
  for (const entry of entries) {
    if (!entry.toLanguage) continue;
    const key = languageCode(entry.toLanguage);
    if (!byCode.has(key)) byCode.set(key, entry.toLanguage);
  }
  return sortByDisplayedName([...byCode.values()], locale);
}

export function sourceOptions(
  entries: AvailableDictionary[],
): DictionarySource[] {
  const present = new Set(entries.map((entry) => entry.source));
  return CATALOGUE_SOURCES.filter((source) => present.has(source));
}

/** A dictionary is paid only when the source sells it. */
export function isPaid(entry: Pick<AvailableDictionary, "source">): boolean {
  return entry.source === "readerDictPaid";
}

/** Formats a time in the 24-hour clock, whatever the locale prefers. */
export function formatTime(value: string, locale: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return new Intl.DateTimeFormat(locale, {
    hour: "2-digit",
    hourCycle: "h23",
    minute: "2-digit",
  }).format(date);
}

export function formatPrice(
  price: { cents: number; currency: string },
  locale: string,
): string {
  const formatter = new Intl.NumberFormat(locale, {
    style: "currency",
    currency: price.currency,
  });
  const digits = formatter.resolvedOptions().maximumFractionDigits ?? 2;
  return formatter.format(price.cents / 10 ** digits);
}

export function sortAvailable(
  entries: AvailableDictionary[],
  locale: string,
  universal: string,
): AvailableDictionary[] {
  const { compare } = new Intl.Collator(locale);
  return entries
    .map((entry) => ({
      entry,
      paid: Number(isPaid(entry)),
      name: availableName(entry, locale, universal),
    }))
    .sort(
      (left, right) => left.paid - right.paid || compare(left.name, right.name),
    )
    .map(({ entry }) => entry);
}

export function filterAvailable(
  entries: AvailableDictionary[],
  options: {
    search: string;
    from: string | null;
    to: string | null;
    source: DictionarySource | "all";
  },
  locale: string,
  universal: string,
): AvailableDictionary[] {
  const query = normalizeSearch(options.search);
  return sortAvailable(
    entries.filter(
      (entry) =>
        (options.source === "all" || entry.source === options.source) &&
        matchesFrom(entry, options.from) &&
        matchesTo(entry, options.to) &&
        (!query ||
          availableSearchText(entry, locale, universal).includes(query)),
    ),
    locale,
    universal,
  );
}
