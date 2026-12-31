import { existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { storybookTest } from "@storybook/addon-vitest/vitest-plugin";
import { playwright } from "@vitest/browser-playwright";
import { chromium } from "playwright";
import { defineConfig } from "vitest/config";

const dirname = path.dirname(fileURLToPath(import.meta.url));

/**
 * Playwright's downloaded Chromium cannot run on NixOS, so accept an explicit
 * system browser, or fall back to one on PATH when Playwright's own browser is
 * not installed. Inside the pinned Playwright container the bundled browser is
 * used and this returns undefined.
 */
function chromiumExecutablePath(): string | undefined {
  const configured =
    process.env.CHROMIUM_PATH ??
    process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH;
  if (configured) return configured;
  if (existsSync(chromium.executablePath())) return undefined;
  for (const dir of (process.env.PATH ?? "").split(path.delimiter)) {
    for (const name of ["chromium", "chromium-browser", "google-chrome"]) {
      const candidate = path.join(dir, name);
      if (existsSync(candidate)) return candidate;
    }
  }
  return undefined;
}

const executablePath = chromiumExecutablePath();

/** The story tests in one browser. */
function storybookProject(
  name: string,
  browser: "chromium" | "firefox",
  launchOptions: { executablePath?: string },
) {
  return {
    extends: true as const,
    plugins: [storybookTest({ configDir: path.join(dirname, ".storybook") })],
    test: {
      name,
      setupFiles: ["./.storybook/vitest.setup.ts"],
      browser: {
        enabled: true,
        headless: true,
        provider: playwright({ launchOptions }),
        instances: [{ browser }],
        expect: {
          toMatchScreenshot: {
            resolveScreenshotPath: ({
              arg,
              ext,
              root,
            }: {
              arg: string;
              ext: string;
              root: string;
            }) => path.resolve(root, "__screenshots__", `${arg}${ext}`),
          },
        },
      },
    },
  };
}

/**
 * Vite reuses its dependency cache while the lockfile and config are the same,
 * so after switching commits it finds newly imported packages only while tests
 * run and reloads the page mid-test. `force` rescans the stories on every start.
 */
export default defineConfig({
  optimizeDeps: {
    force: true,
    include: [
      "@cloudflare/kumo",
      "@cloudflare/kumo/components/dropdown",
      "@cloudflare/kumo/components/sidebar",
      "fumadocs-core/utils/hast-to-jsx",
      "fumadocs-ui/mdx",
      "react-dom/server",
      "remark",
      "remark-gfm",
      "remark-rehype",
    ],
  },
  define: {
    __STORYBOOK_VISUAL__: JSON.stringify(process.env.STORYBOOK_VISUAL === "1"),
  },
  test: {
    projects: [
      storybookProject(
        "storybook",
        "chromium",
        executablePath ? { executablePath } : {},
      ),
      storybookProject("storybook-firefox", "firefox", {}),
    ],
  },
});
