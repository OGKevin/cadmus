import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  generateTemplates,
  localeCodes,
  orphanedPoErrors,
  templatePathForPage,
  userGuidePages,
  walkFiles,
} from "./guide-po.mjs";

const scriptDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(scriptDir, "..", "..");
const check = process.argv.includes("--check");
for (const argument of process.argv.slice(2)) {
  if (argument !== "--check") {
    throw new Error(`Unknown argument: ${argument}`);
  }
}

const pages = userGuidePages(repoRoot);
const generated = generateTemplates(repoRoot, pages);
const templatesRoot = join(repoRoot, "docs", "po", "templates");
const expectedTemplates = new Map(
  [...generated.entries()].map(([page, text]) => [
    templatePathForPage(page),
    text,
  ]),
);
const locales = localeCodes(repoRoot).filter((locale) => locale !== "en");
const orphanErrors = orphanedPoErrors(repoRoot, pages, locales);

if (check) {
  const problems = [...orphanErrors];
  const committed = new Map(
    walkFiles(templatesRoot, ".pot").map((path) => [
      path,
      readFileSync(join(templatesRoot, path), "utf8"),
    ]),
  );
  for (const [path, content] of expectedTemplates) {
    if (!committed.has(path)) {
      problems.push(`missing ${path}`);
    } else if (committed.get(path) !== content) {
      problems.push(`outdated ${path}`);
    }
  }
  for (const path of committed.keys()) {
    if (!expectedTemplates.has(path)) {
      problems.push(`orphaned ${path}`);
    }
  }
  if (problems.length > 0) {
    throw new Error(
      `Translation templates are out of date or orphaned POs exist:\n${problems.join("\n")}\nRun: cd website && npm run translations:extract`,
    );
  }
  console.log(
    `Translation templates are up to date and no orphaned POs exist (${expectedTemplates.size} pages, ${locales.length} locales)`,
  );
} else {
  if (orphanErrors.length > 0) {
    throw new Error(orphanErrors.join("\n"));
  }

  rmSync(templatesRoot, { recursive: true, force: true });
  for (const [path, content] of expectedTemplates) {
    const destination = join(templatesRoot, path);
    mkdirSync(dirname(destination), { recursive: true });
    writeFileSync(destination, content);
  }
  console.log(`Wrote ${expectedTemplates.size} translation templates`);
}
