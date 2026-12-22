import { copyFileSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  localeCodes,
  orphanedPoErrors,
  pagePathForTemplate,
  parsePoFile,
  poPathForTemplate,
  runTool,
  userGuidePages,
  validateCalloutMarkers,
  walkFiles,
} from "./guide-po.mjs";

const scriptDir = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(scriptDir, "..", "..");
const templatesRoot = join(repoRoot, "docs", "po", "templates");
const outputRoot = join(repoRoot, "docs", "i18n");

const templates = walkFiles(templatesRoot, ".pot");
if (templates.length === 0) {
  throw new Error(
    `No translation templates found in ${templatesRoot}. Run: cd website && npm run translations:extract`,
  );
}

const locales = localeCodes(repoRoot).filter((locale) => locale !== "en");
const orphanErrors = orphanedPoErrors(
  repoRoot,
  userGuidePages(repoRoot),
  locales,
);
if (orphanErrors.length > 0) {
  throw new Error(orphanErrors.join("\n"));
}
rmSync(outputRoot, { recursive: true, force: true });
mkdirSync(outputRoot, { recursive: true });

for (const locale of locales) {
  const poRoot = join(repoRoot, "docs", "po", locale);
  const existingPos = new Set(walkFiles(poRoot, ".po"));
  for (const template of templates) {
    const page = pagePathForTemplate(template);
    const poRel = poPathForTemplate(template);
    if (existingPos.has(poRel)) {
      validateCalloutMarkers(parsePoFile(join(poRoot, poRel)), {
        page,
        locale,
      });
    }
  }

  const localeOutput = join(outputRoot, locale);
  mkdirSync(localeOutput, { recursive: true });
  if (existingPos.size > 0) {
    runTool(repoRoot, "po2md", [
      "-i",
      poRoot,
      "-t",
      join(repoRoot, "docs", "src"),
      "-o",
      localeOutput,
      "--maxlinelength=0",
      "--no-code-blocks",
      "--no-placeholders",
      "--progress=none",
      "--nofuzzy",
    ]);
  }
  for (const template of templates) {
    const page = pagePathForTemplate(template);
    const poRel = poPathForTemplate(template);
    const output = join(localeOutput, page);
    if (existingPos.has(poRel)) {
      if (!existsSync(output)) {
        throw new Error(`po2md did not produce ${locale} ${page}: ${output}`);
      }
    } else {
      mkdirSync(dirname(output), { recursive: true });
      copyFileSync(join(repoRoot, "docs", "src", page), output);
      console.log(`No ${locale} PO file for ${page}; publishing English`);
    }
  }
  console.log(
    `Generated ${locale} guide translations (${templates.length} pages)`,
  );
}
