import type { DocsSearchIndex } from "./types.ts";

const basePath = process.env.NEXT_PUBLIC_BASE_PATH ?? "";
const INDEX_URL = `${basePath}/_shared/docs-search.json`;

let pending: Promise<DocsSearchIndex> | null = null;

export function searchIndexUrl(): string {
  return INDEX_URL;
}

export function loadDocsSearchIndex(): Promise<DocsSearchIndex> {
  if (!pending) {
    pending = fetch(INDEX_URL)
      .then(async (response) => {
        if (!response.ok) {
          throw new Error(`Search index request failed: ${response.status}`);
        }
        const data = (await response.json()) as DocsSearchIndex;
        if (data?.version !== 1 || !Array.isArray(data.pages)) {
          throw new Error("Search index has an unexpected format");
        }
        return data;
      })
      .catch((error: unknown) => {
        pending = null;
        throw error;
      });
  }
  return pending;
}
