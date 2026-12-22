import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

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

function playwrightVersion() {
  const lock = JSON.parse(
    readFileSync(join(websiteDir, "package-lock.json"), "utf8"),
  );
  const version = lock.packages?.["node_modules/playwright"]?.version;
  if (!version) {
    throw new Error(
      "Could not find playwright in package-lock.json; run npm install first.",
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
 * persist the npm cache across runs.
 */
const nodeModulesVolume = "cadmus-storybook-node_modules";
const npmCacheVolume = "cadmus-storybook-npm-cache";

const testCommand = update
  ? "npx vitest run --project=storybook --update"
  : "npx vitest run --project=storybook";

/**
 * Mounts the repository root so `prestorybook` sees the repository and the
 * git version, matching CI, while the website node_modules stays container-only.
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
  `${npmCacheVolume}:/root/.npm`,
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
  `npm ci && npm run prestorybook && ${testCommand}`,
];

console.log(`[storybook-test-container] ${runtime} image ${image}`);
const result = spawnSync(runtime, args, { cwd: websiteDir, stdio: "inherit" });
if (result.error) throw result.error;
process.exit(result.status ?? 1);
