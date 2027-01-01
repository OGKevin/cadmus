#!/usr/bin/env bun
// Renders every guide diagram once for both the site's JavaScript-off fallback
// and the EPUB. The exported helpers are also imported by the EPUB build.

import { execFile } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  statSync,
} from "node:fs";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { remark } from "remark";
import remarkGfm from "remark-gfm";
import {
  diagramId,
  normalizeMermaid,
} from "../components/guide/media/diagram-id.mjs";
import { collectMermaidNodes } from "../lib/guide/markdown.ts";

const execFileAsync = promisify(execFile);
const websiteRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = resolve(websiteRoot, "..");
const outputRoot = join(websiteRoot, "public", "_shared", "guide-diagrams");
const mmdc = join(repoRoot, "node_modules", ".bin", "mmdc");

export { diagramId, normalizeMermaid };

export function guideDiagramPath(code, theme = "light") {
  if (theme !== "light" && theme !== "dark") {
    throw new Error(`Unknown diagram theme: ${theme}`);
  }
  return join(outputRoot, `${diagramId(code)}-${theme}.png`);
}

function systemChromium() {
  for (const explicit of [
    process.env.CHROMIUM_PATH,
    process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH,
  ]) {
    if (explicit && existsSync(explicit)) {
      return explicit;
    }
  }
  for (const directory of (process.env.PATH ?? "").split(delimiter)) {
    for (const name of ["chromium", "chromium-browser", "google-chrome"]) {
      const candidate = join(directory, name);
      if (existsSync(candidate)) {
        return candidate;
      }
    }
  }
  const common = [
    process.env.USER
      ? `/etc/profiles/per-user/${process.env.USER}/bin/chromium`
      : undefined,
    "/run/current-system/sw/bin/chromium",
    "/usr/bin/chromium",
  ];
  return common.filter(Boolean).find(existsSync);
}

function chromeHeadlessExecutable() {
  const explicit = process.env.PUPPETEER_EXECUTABLE_PATH;
  if (explicit && existsSync(explicit)) {
    return explicit;
  }
  const system = systemChromium();
  if (system) {
    return system;
  }
  const caches = [
    process.env.PUPPETEER_CACHE_DIR,
    join(homedir(), ".cache", "puppeteer"),
  ].filter((path) => path && existsSync(path));
  const platformDirs = [
    "chrome-headless-shell-linux64",
    "chrome-headless-shell-linux-x64",
    "chrome-headless-shell-mac-arm64",
    "chrome-headless-shell",
  ];
  for (const cache of caches) {
    const browsers = join(cache, "chrome-headless-shell");
    if (!existsSync(browsers)) {
      continue;
    }
    const versions = readdirSync(browsers).sort().reverse();
    for (const version of versions) {
      for (const platform of platformDirs) {
        const executable = join(
          browsers,
          version,
          platform,
          "chrome-headless-shell",
        );
        if (existsSync(executable)) {
          return executable;
        }
      }
    }
  }
  return undefined;
}

const chromiumTimeout = /^[ \t]*(?:TimeoutError|ProtocolError):.*timed out/im;

/**
 * Runs `run`, and runs it once more if Chromium timed out, because Chromium in
 * CI sometimes starts or answers too slowly. Every other failure, such as a
 * wrong diagram, is thrown at once.
 */
export async function retryOnChromiumTimeout(run) {
  try {
    return await run();
  } catch (error) {
    if (!chromiumTimeout.test(error.stderr ?? "")) {
      throw error;
    }
    console.warn("Chromium timed out while rendering a diagram, retrying once");
    return await run();
  }
}

export async function renderDiagramPng(code, theme = "light") {
  const output = guideDiagramPath(code, theme);
  if (existsSync(output) && statSync(output).size > 0) {
    return output;
  }

  const normalized = normalizeMermaid(code);
  if (!existsSync(mmdc)) {
    throw new Error(
      `Mermaid CLI not found at ${mmdc}. Run \`bun install\` in the repository root (or \`devenv tasks run root:install\`) and retry.`,
    );
  }
  const tempDir = mkdtempSync(join(tmpdir(), "cadmus-diagram-"));
  const input = join(tempDir, "diagram.mmd");
  let config;
  try {
    writeFileSync(input, normalized, "utf8");
    const args = [
      "-i",
      input,
      "-o",
      output,
      "-t",
      theme === "dark" ? "dark" : "default",
      "-b",
      "transparent",
      "-s",
      "2",
    ];
    const launchArgs = process.env.PUPPETEER_ARGS?.trim()
      ? process.env.PUPPETEER_ARGS.trim().split(/\s+/)
      : process.env.CI || process.env.GITHUB_ACTIONS
        ? ["--no-sandbox"]
        : [];
    if (launchArgs.length > 0) {
      config = join(tempDir, "puppeteer.json");
      writeFileSync(config, JSON.stringify({ args: launchArgs }), "utf8");
      args.push("--puppeteerConfigFile", config);
    }
    const executable = chromeHeadlessExecutable();
    const env = { ...process.env };
    if (executable) {
      env.PUPPETEER_EXECUTABLE_PATH = executable;
    }
    mkdirSync(dirname(output), { recursive: true });
    await retryOnChromiumTimeout(() =>
      execFileAsync(mmdc, args, {
        cwd: repoRoot,
        env,
        maxBuffer: 8 * 1024 * 1024,
      }),
    );
    if (!existsSync(output) || statSync(output).size === 0) {
      throw new Error("mmdc wrote no image");
    }
    return output;
  } catch (error) {
    const detail = error.stderr || error.stdout || error.message;
    throw new Error(
      `Failed to render Mermaid diagram ${diagramId(normalized)} (${theme}): ${detail}`,
    );
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
}

function markdownFiles(directory) {
  if (!existsSync(directory)) {
    return [];
  }
  const files = [];
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) {
      files.push(...markdownFiles(path));
    } else if (entry.isFile() && entry.name.endsWith(".md")) {
      files.push(path);
    }
  }
  return files;
}

function guideDiagrams() {
  const roots = [join(repoRoot, "docs", "src"), join(repoRoot, "docs", "i18n")];
  const processor = remark().use(remarkGfm);
  const codes = new Map();
  for (const root of roots) {
    for (const file of markdownFiles(root)) {
      const tree = processor.parse(readFileSync(file, "utf8"));
      for (const node of collectMermaidNodes(tree)) {
        const code = normalizeMermaid(node.value ?? "");
        if (code) {
          codes.set(diagramId(code), code);
        }
      }
    }
  }
  return [...codes.values()];
}

async function buildAll() {
  const codes = guideDiagrams();
  const keep = new Set(
    codes.flatMap((code) =>
      ["light", "dark"].map((theme) => `${diagramId(code)}-${theme}.png`),
    ),
  );
  if (existsSync(outputRoot)) {
    for (const name of readdirSync(outputRoot)) {
      if (name.endsWith(".png") && !keep.has(name)) {
        rmSync(join(outputRoot, name), { force: true });
      }
    }
  }
  const jobs = codes.flatMap((code) => [
    { code, theme: "light" },
    { code, theme: "dark" },
  ]);
  for (let index = 0; index < jobs.length; index += 4) {
    await Promise.all(
      jobs
        .slice(index, index + 4)
        .map(({ code, theme }) => renderDiagramPng(code, theme)),
    );
  }
  console.log(
    `Guide diagrams: ${codes.length} charts, ${jobs.length} PNGs in public/_shared/guide-diagrams`,
  );
}

if (
  process.argv[1] &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  await buildAll();
}
