import type { LookUpResponse } from "../../../lib/companion-dictionary-lookup.ts";

export type CacheDictionary = {
  id: string;
  version: string;
  fileDate: string;
  indexing: { indexed: number; total: number } | null;
};

export function lookupCacheKey(word: string): string {
  return word.trim();
}

export function lookUpCacheSignature(
  dictionaries: readonly CacheDictionary[],
): string {
  return JSON.stringify(
    dictionaries
      .map((dictionary) => [
        dictionary.id,
        dictionary.version,
        dictionary.fileDate,
        dictionary.indexing === null ? "ready" : "indexing",
      ])
      .sort((first, second) =>
        String(first[0]).localeCompare(String(second[0])),
      ),
  );
}

export function isCacheableLookUp(response: LookUpResponse): boolean {
  return response.dictionaries.every(
    (match) => match.problem === "unspecified",
  );
}

export class LookUpCache {
  private signature: string | null = null;
  private entries = new Map<string, LookUpResponse>();
  private limit: number;

  constructor(limit: number) {
    this.limit = limit;
  }

  sync(signature: string) {
    if (signature === this.signature) return;
    this.signature = signature;
    this.entries.clear();
  }

  get(word: string): LookUpResponse | undefined {
    return this.entries.get(lookupCacheKey(word));
  }

  set(signature: string, word: string, response: LookUpResponse) {
    if (signature !== this.signature) return;
    if (!isCacheableLookUp(response)) return;
    const key = lookupCacheKey(word);
    this.entries.delete(key);
    this.entries.set(key, response);
    while (this.entries.size > this.limit) {
      const oldest = this.entries.keys().next().value;
      if (oldest === undefined) break;
      this.entries.delete(oldest);
    }
  }

  get size(): number {
    return this.entries.size;
  }
}
