import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { JSONC } from "bun";

const __dirname = dirname(fileURLToPath(import.meta.url));
const websiteDir = join(__dirname, "..");
const repoRoot = join(websiteDir, "..");
const update = process.argv.includes("--update");

function containerRuntime() {
  if (process.env.CONTAINER_RUNTIME) return process.env.CONTAINER_RUNTIME;
  for (const runtime of ["podman", "docker"]) {
    const probe = spawnSync(runtime, ["--version"], { stdio: "ignore" });
    if (probe.status === 0) return runtime;
  }
  throw new Error(
    "Neither podman nor docker is available; install one to run the Storybook tests in the Playwright container.",
  );
}

function bunVersion() {
  const version = readFileSync(join(repoRoot, ".bun-version"), "utf8").trim();
  if (!version) {
    throw new Error("Could not read the Bun version from .bun-version.");
  }
  return version;
}

function playwrightVersion() {
  const lock = JSONC.parse(readFileSync(join(websiteDir, "bun.lock"), "utf8"));
  const version = lock.packages?.playwright?.[0]?.split("@").at(-1);
  if (!version) {
    throw new Error(
      "Could not find playwright in bun.lock; run bun install in website/ first.",
    );
  }
  return version;
}

const runtime = containerRuntime();
const image =
  process.env.PLAYWRIGHT_IMAGE ??
  `mcr.microsoft.com/playwright:v${playwrightVersion()}-noble`;
/**
 * Named volumes keep the container's node_modules out of the host checkout
 * (NixOS node_modules is not compatible with the container's glibc) and
 * persist the Bun package cache across runs.
 */
const nodeModulesVolume = "cadmus-storybook-node_modules";
const bunCacheVolume = "cadmus-storybook-bun-cache";

const testCommand = update
  ? "bun run test-storybook -- --update"
  : "bun run test-storybook && STORYBOOK_VISUAL=0 bun run test-storybook:firefox";

/**
 * Mounts the repository root so `prestorybook` sees the repository and the
 * git version, matching CI, while the website node_modules stays container-only.
 * The Playwright image ships Node and npm, so npm installs the pinned Bun.
 */
const args = [
  "run",
  "--rm",
  "--init",
  "--ipc=host",
  "-v",
  `${repoRoot}:/work`,
  "-v",
  `${nodeModulesVolume}:/work/website/node_modules`,
  "-v",
  `${bunCacheVolume}:/root/.bun/install/cache`,
  "-w",
  "/work/website",
  "-e",
  "STORYBOOK_VISUAL=1",
  "-e",
  "CI=true",
  image,
  "bash",
  "-euo",
  "pipefail",
  "-c",
  `npm install -g bun@${bunVersion()} && bun install --frozen-lockfile && bun run prestorybook && ${testCommand}`,
];

console.log(`[storybook-test-container] ${runtime} image ${image}`);
const result = spawnSync(runtime, args, { cwd: websiteDir, stdio: "inherit" });
if (result.error) throw result.error;
process.exit(result.status ?? 1);
