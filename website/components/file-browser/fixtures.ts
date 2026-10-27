import type { DirectoryListing } from "@/lib/companion";

const PIXEL_PNG = (() => {
  const binary = atob(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  );
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return new Blob([bytes.buffer], { type: "image/png" });
})();

export async function mockListDirectory(
  path: string,
): Promise<DirectoryListing> {
  const root = "/mnt/onboard";
  const listings: Record<string, DirectoryListing> = {
    [root]: {
      path: root,
      parent: null,
      entries: [
        { name: "books", path: `${root}/books`, directory: true },
        { name: "cover.png", path: `${root}/cover.png`, directory: false },
        { name: "docs", path: `${root}/docs`, directory: true },
      ],
    },
    [`${root}/books`]: {
      path: `${root}/books`,
      parent: root,
      entries: [
        {
          name: "fiction",
          path: `${root}/books/fiction`,
          directory: true,
        },
      ],
    },
    [`${root}/books/fiction`]: {
      path: `${root}/books/fiction`,
      parent: `${root}/books`,
      entries: [],
    },
    [`${root}/docs`]: {
      path: `${root}/docs`,
      parent: root,
      entries: [],
    },
  };
  const requested = path || root;
  return listings[requested] ?? { path: requested, parent: root, entries: [] };
}

export async function mockGetFile(): Promise<Blob> {
  return PIXEL_PNG;
}
