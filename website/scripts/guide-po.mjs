import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import gettextParser from "gettext-parser";

const CALLOUT_MARKER_RE = /\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]/gi;

export const EXCLUDED_DOC_PREFIXES = ["contributing/", "investigations/"];

export function walkFiles(directory, extension, base = directory, output = []) {
  if (!existsSync(directory)) {
    return output;
  }
  for (const name of readdirSync(directory).sort()) {
    const path = join(directory, name);
    if (statSync(path).isDirectory()) {
      walkFiles(path, extension, base, output);
    } else if (path.endsWith(extension)) {
      output.push(relative(base, path).split(sep).join("/"));
    }
  }
  return output;
}

export function userGuidePages(repoRoot) {
  const sourceRoot = join(repoRoot, "docs", "src");
  return walkFiles(sourceRoot, ".md")
    .filter(
      (page) =>
        !EXCLUDED_DOC_PREFIXES.some((prefix) => page.startsWith(prefix)),
    )
    .sort();
}

export function localeCodes(repoRoot) {
  const messagesRoot = join(repoRoot, "website", "messages");
  return readdirSync(messagesRoot)
    .filter((name) => name.endsWith(".json"))
    .map((name) => name.slice(0, -5))
    .sort();
}

export function parsePo(text) {
  return gettextParser.po.parse(text);
}

export function parsePoFile(path) {
  return parsePo(readFileSync(path, "utf8"));
}

export function orphanedPoErrors(repoRoot, pages, locales) {
  const expected = new Set(pages.map(poPathForPage));
  const errors = [];
  for (const locale of locales) {
    const localeRoot = join(repoRoot, "docs", "po", locale);
    for (const path of walkFiles(localeRoot, ".po")) {
      if (expected.has(path)) {
        continue;
      }
      const parsed = parsePo(readFileSync(join(localeRoot, path), "utf8"));
      const translations = countTranslations(parsed);
      errors.push(
        `Orphaned ${locale} PO file docs/po/${locale}/${path} holds ${translations} translation(s). Move the PO to the matching page path or delete it deliberately.`,
      );
    }
  }
  return errors;
}

function isHeader(context, msgid) {
  return context === "" && msgid === "";
}

function entryMsgstrs(entry) {
  if (Array.isArray(entry.msgstr)) {
    return entry.msgstr;
  }
  if (typeof entry.msgstr === "string") {
    return [entry.msgstr];
  }
  return [];
}

function isFuzzy(entry) {
  return String(entry.comments?.flag ?? "")
    .split(",")
    .map((flag) => flag.trim())
    .includes("fuzzy");
}

function forEachEntry(parsed, callback) {
  for (const section of [parsed.translations ?? {}, parsed.obsolete ?? {}]) {
    for (const [context, entries] of Object.entries(section)) {
      for (const [msgid, entry] of Object.entries(entries ?? {})) {
        if (!entry || isHeader(context, msgid)) {
          continue;
        }
        callback(entry, context, msgid);
      }
    }
  }
}

export function countTranslations(parsed) {
  let count = 0;
  forEachEntry(parsed, (entry) => {
    if (entryMsgstrs(entry).some((value) => value.length > 0)) {
      count += 1;
    }
  });
  return count;
}

function calloutMarkers(text) {
  return [...text.matchAll(CALLOUT_MARKER_RE)].map((match) =>
    match[1].toUpperCase(),
  );
}

export function validateCalloutMarkers(parsed, { page, locale }) {
  forEachEntry(parsed, (entry) => {
    if (isFuzzy(entry)) {
      return;
    }
    const translations = entryMsgstrs(entry).filter(
      (value) => value.length > 0,
    );
    if (translations.length === 0) {
      return;
    }
    const sourceMarkers = calloutMarkers(entry.msgid);
    if (sourceMarkers.length === 0) {
      return;
    }
    for (const msgstr of translations) {
      const translatedMarkers = calloutMarkers(msgstr);
      if (sourceMarkers.join(",") !== translatedMarkers.join(",")) {
        throw new Error(
          `Callout marker changed or dropped in ${locale} ${page} for string ${JSON.stringify(
            entry.msgid,
          )}: ${JSON.stringify(msgstr)}`,
        );
      }
    }
  });
}

export function normalizeTemplatePot(raw, page) {
  const text = raw.replace(/\r\n/g, "\n");
  const headerEnd = text.indexOf("\n\n");
  if (headerEnd === -1) {
    throw new Error(`POT for ${page} has no header separator`);
  }
  const header = text
    .slice(0, headerEnd)
    .replace(/POT-Creation-Date: [^\\]*\\n/g, "")
    .replace(/PO-Revision-Date: [^\\]*\\n/g, "");
  const entries = text
    .slice(headerEnd)
    .replace(/(?:^#: .*\n)+/gm, `#: docs/src/${page}\n`);
  return `${header}${entries}`;
}

function toolkitBinary(repoRoot, name) {
  const local = join(repoRoot, ".cache", "translate-toolkit", "bin", name);
  return existsSync(local) ? local : name;
}

export function runTool(repoRoot, name, args, { cwd = repoRoot } = {}) {
  const result = spawnSync(toolkitBinary(repoRoot, name), args, {
    cwd,
    encoding: "utf8",
  });
  if (result.error) {
    if (result.error.code === "ENOENT") {
      throw new Error(
        `Missing translation tool ${name}. Run bash website/scripts/install-translate-toolkit.sh.`,
      );
    }
    throw result.error;
  }
  if (result.status !== 0) {
    throw new Error(
      `${name} failed with exit code ${result.status}:\n${result.stderr}${result.stdout}`,
    );
  }
  return result;
}

export function generateTemplates(repoRoot, pages) {
  const stage = mkdtempSync(join(tmpdir(), "cadmus-guide-source-"));
  const output = join(stage, "out");
  try {
    for (const page of pages) {
      const destination = join(stage, "docs", "src", page);
      mkdirSync(dirname(destination), { recursive: true });
      copyFileSync(join(repoRoot, "docs", "src", page), destination);
    }
    mkdirSync(output, { recursive: true });
    runTool(
      repoRoot,
      "md2po",
      [
        "-i",
        "docs/src",
        "-o",
        "out",
        "--pot",
        "--multifile=single",
        "--maxlinelength=0",
        "--no-code-blocks",
        "--no-placeholders",
        "--duplicates=merge",
        "--progress=none",
      ],
      { cwd: stage },
    );
    const generated = new Map();
    for (const pot of walkFiles(output, ".pot")) {
      const page = pot.replace(/\.pot$/, ".md");
      const raw = readFileSync(join(output, pot), "utf8");
      generated.set(page, normalizeTemplatePot(raw, page));
    }
    for (const page of pages) {
      if (!generated.has(page)) {
        throw new Error(`md2po did not produce a template for ${page}`);
      }
    }
    return generated;
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

export function templatePathForPage(page) {
  return page.replace(/\.md$/, ".pot");
}

export function poPathForPage(page) {
  return page.replace(/\.md$/, ".po");
}

export function poPathForTemplate(template) {
  return template.replace(/\.pot$/, ".po");
}

export function pagePathForTemplate(template) {
  return template.replace(/\.pot$/, ".md");
}

export function resolveScriptRoot(metaUrl) {
  return resolve(dirname(new URL(metaUrl).pathname), "..", "..");
}
