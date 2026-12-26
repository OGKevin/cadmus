import type {
  AvailableDictionary,
  DictionarySource,
  InstalledDictionary,
} from "@/lib/companion";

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

/** Language name in the page locale, falling back to the BCP 47 code. */
export function languageName(code: string, locale: string): string {
  if (!code) return "";
  try {
    return (
      new Intl.DisplayNames([locale], { type: "language" }).of(code) || code
    );
  } catch {
    return code;
  }
}

/**
 * A dictionary is named by its language in the page locale and, when
 * different, its native name.
 */
export function languageLabel(code: string, locale: string): string {
  if (!code) return "";
  const translated = languageName(code, locale);
  const native = languageName(code, code);
  return native && translated.toLowerCase() !== native.toLowerCase()
    ? `${translated} · ${native}`
    : translated || native || code;
}

export function availableName(entry: AvailableDictionary, locale: string) {
  return languageLabel(entry.fromLanguage, locale) || entry.id;
}

/** A Manually added dictionary keeps the name it has on the e-reader. */
export function installedName(
  dictionary: InstalledDictionary,
  locale: string,
): string {
  const language =
    dictionary.source === "manual"
      ? ""
      : languageLabel(dictionary.fromLanguage, locale);
  return language || dictionary.label || dictionary.id;
}

export function normalizeSearch(value: string): string {
  return value
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .trim();
}

/** Search matches translated and native names, as well as the language code. */
export function availableSearchText(
  entry: AvailableDictionary,
  locale: string,
): string {
  const from = entry.fromLanguage;
  return normalizeSearch(
    [
      availableName(entry, locale),
      languageName(from, locale),
      languageName(from, from),
      from,
    ].join(" "),
  );
}

export function languageCode(code: string): string {
  return code.trim().toLowerCase().split("-")[0] ?? "";
}

export function matchesLanguage(
  entry: Pick<AvailableDictionary, "fromLanguage">,
  selected: string | null,
): boolean {
  if (!selected) return true;
  return languageCode(entry.fromLanguage) === languageCode(selected);
}

/** Unique language codes offered by the catalogue, sorted by displayed name. */
export function languageOptions(
  entries: AvailableDictionary[],
  locale: string,
): string[] {
  const byCode = new Map<string, string>();
  for (const entry of entries) {
    const code = entry.fromLanguage;
    if (!code) continue;
    const key = languageCode(code);
    if (!byCode.has(key)) byCode.set(key, code);
  }
  return [...byCode.values()].sort((left, right) =>
    languageName(left, locale).localeCompare(
      languageName(right, locale),
      locale,
    ),
  );
}

export function sourceOptions(
  entries: AvailableDictionary[],
): DictionarySource[] {
  const present = new Set(entries.map((entry) => entry.source));
  return CATALOGUE_SOURCES.filter((source) => present.has(source));
}

export function sortAvailable(
  entries: AvailableDictionary[],
  locale: string,
): AvailableDictionary[] {
  return [...entries].sort((left, right) =>
    availableName(left, locale).localeCompare(
      availableName(right, locale),
      locale,
    ),
  );
}

export function filterAvailable(
  entries: AvailableDictionary[],
  options: {
    search: string;
    language: string | null;
    source: DictionarySource | "all";
  },
  locale: string,
): AvailableDictionary[] {
  const query = normalizeSearch(options.search);
  return sortAvailable(
    entries.filter(
      (entry) =>
        (options.source === "all" || entry.source === options.source) &&
        matchesLanguage(entry, options.language) &&
        (!query || availableSearchText(entry, locale).includes(query)),
    ),
    locale,
  );
}
