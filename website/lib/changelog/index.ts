import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseChangelog, type ChangelogDocument } from "./parse.ts";

export type {
  ChangelogDocument,
  ChangelogItem,
  ChangelogProseSection,
  ChangelogRelease,
  ChangelogSection,
  ChangelogSectionKind,
} from "./parse.ts";
export { parseChangelog, releaseAnchor } from "./parse.ts";

function findRepoRoot(start: string): string {
  for (const candidate of [
    start,
    resolve(start, ".."),
    resolve(start, "../.."),
  ]) {
    if (existsSync(join(candidate, "CHANGELOG.md"))) {
      return candidate;
    }
  }
  throw new Error(`Could not find CHANGELOG.md from ${start}`);
}

function defaultRepoRoot(): string {
  const moduleDir = dirname(fileURLToPath(import.meta.url));
  const candidates = [
    process.cwd(),
    resolve(moduleDir, "../.."),
    resolve(moduleDir, "../../.."),
  ];
  for (const candidate of candidates) {
    if (existsSync(join(candidate, "CHANGELOG.md"))) {
      return candidate;
    }
  }
  return findRepoRoot(moduleDir);
}

const cache = new Map<string, ChangelogDocument>();

export function getChangelogDocument(
  options: {
    repoRoot?: string;
    path?: string;
  } = {},
): ChangelogDocument {
  const path =
    options.path ?? join(options.repoRoot ?? defaultRepoRoot(), "CHANGELOG.md");
  const cached = cache.get(path);
  if (cached) return cached;
  if (!existsSync(path)) {
    throw new Error(`Changelog file not found: ${path}`);
  }
  const document = parseChangelog(readFileSync(path, "utf8"));
  cache.set(path, document);
  return document;
}
