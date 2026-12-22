import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { getChangelogDocument } from "../lib/changelog/index.ts";
import { createGuideData } from "../lib/guide/index.ts";
import { buildSearchIndex } from "../lib/search/build.ts";

const scriptDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(scriptDir, "../..");
const output = join(repoRoot, "website/public/_shared/docs-search.json");

const guide = createGuideData({ repoRoot });
const changelog = getChangelogDocument({ repoRoot });
const index = buildSearchIndex(guide, changelog, {
  messagesRoot: join(repoRoot, "website", "messages"),
});

mkdirSync(dirname(output), { recursive: true });
writeFileSync(output, `${JSON.stringify(index)}\n`);
