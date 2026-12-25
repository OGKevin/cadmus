import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import { type ReactNode, useLayoutEffect } from "react";
import { settingsFixture } from "@/components/companion-categories/fixture";
import { expect, fn, screen, userEvent, waitFor, within } from "storybook/test";
import type {
  OtaBuildStatus,
  OtaOverview,
  OtaPullRequest,
} from "@/lib/companion";
import type { CompanionConnectionApi } from "@/components/companion-connection/index";
import type { CompanionOtaApi } from "@/components/companion-ota/index";
import { settle } from "@/lib/story-test";
import { CompanionPage } from "./companion";

function CleanHash({ children }: { children: ReactNode }) {
  useLayoutEffect(() => {
    const clean = `${window.location.pathname}${window.location.search}`;
    if (window.location.hash) window.history.replaceState(null, "", clean);
    return () => {
      if (window.location.hash) {
        window.history.replaceState(
          null,
          "",
          `${window.location.pathname}${window.location.search}`,
        );
      }
    };
  }, []);
  return <>{children}</>;
}

const withCleanHash: Decorator = (Story) => (
  <CleanHash>
    <Story />
  </CleanHash>
);

const meta: Meta<typeof CompanionPage> = {
  title: "Companion/Page",
  component: CompanionPage,
  parameters: { layout: "fullscreen", pageChrome: true, siteHeader: false },
  decorators: [withCleanHash],
};

export default meta;
type Story = StoryObj<typeof CompanionPage>;

const instructionsText =
  "Turn Companion on, then open the address shown on your e-reader.";

export const Instructions: Story = {
  tags: ["visual"],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const instruction = canvas.getByText(instructionsText);
    expect(instruction).toBeVisible();
    expect(canvas.queryByText("Device name")).toBeNull();

    const trigger = canvas.getByRole("button", {
      name: "Overview, switch area",
    });
    await userEvent.click(trigger);
    await waitFor(() =>
      expect(within(document.body).getByRole("menu")).toBeVisible(),
    );
    const menu = within(document.body);
    expect(menu.queryByRole("menuitem", { name: "Settings" })).toBeNull();
    expect(menu.queryByRole("menuitem", { name: "Logs" })).toBeNull();
    expect(menu.queryByRole("menuitem", { name: "OTA update" })).toBeNull();
    expect(menu.getByRole("menuitem", { name: "Docs" })).toHaveAttribute(
      "href",
      "/en/guide/",
    );
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
    await waitFor(() => expect(trigger).toHaveFocus());
    expect(instruction).toBeVisible();
    await settle();
  },
};

const hostname = "cadmus-01a15843796a7710ada3dcc67bba96aa";

export const Home: Story = {
  tags: ["visual"],
  args: {
    token: "123456",
    status: {
      version: "v0.12.0",
      hostname,
      locale: "en",
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(canvas.getByText("Device name")).toBeVisible();
    expect(canvas.getByText(hostname)).toBeVisible();
    expect(canvas.getByText("Device language")).toBeVisible();
    expect(canvas.getByText("en")).toBeVisible();
    expect(canvas.getByText("Version")).toBeVisible();
    expect(canvas.getByText("v0.12.0")).toBeVisible();
    expect(canvas.getByRole("link", { name: "User Guide" })).toHaveAttribute(
      "href",
      "/en/guide/",
    );
    expect(canvas.getByRole("link", { name: "API Explorer" })).toHaveAttribute(
      "href",
      "/en/api-explorer/",
    );
    expect(canvas.getByRole("link", { name: "Rust API" })).toHaveAttribute(
      "href",
      "/en/api/cadmus_core/",
    );
    expect(canvas.getByRole("button", { name: "Settings" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "Logs" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "OTA update" })).toBeVisible();
    expect(canvas.queryByRole("button", { name: /^Cadmus/ })).toBeNull();
    await settle();
  },
};

const connectedConnection: CompanionConnectionApi = {
  watch: (onEvent, signal) => {
    onEvent({
      kind: "status",
      status: { version: "v0.12.0", hostname, locale: "en" },
    });
    const { promise, resolve } = Promise.withResolvers<void>();
    const keepAlive = setInterval(() => onEvent({ kind: "keepAlive" }), 5_000);
    signal?.addEventListener("abort", () => {
      clearInterval(keepAlive);
      resolve();
    });
    return promise;
  },
  checkPin: async () => {},
};

export const OverviewReturnsHome: Story = {
  args: {
    token: "123456",
    settings: settingsFixture,
    view: "settings",
    status: {
      version: "v0.12.0",
      hostname,
      locale: "en",
    },
    connection: connectedConnection,
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      canvas.getByRole("button", { name: "Settings, switch area" }),
    );
    await waitFor(() =>
      expect(within(document.body).getByRole("menu")).toBeVisible(),
    );
    await waitFor(() =>
      expect(
        within(document.body).getByRole("menuitem", { name: "Overview" }),
      ).toBeVisible(),
    );
    await userEvent.click(
      within(document.body).getByRole("menuitem", { name: "Overview" }),
    );
    await waitFor(() => expect(window.location.hash).toBe(""));
    expect(canvas.getByText("Version")).toBeVisible();
    expect(canvas.getByText("v0.12.0")).toBeVisible();
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
    await settle();
  },
};

export const Editor: Story = {
  tags: ["visual"],
  args: { settings: settingsFixture, view: "settings" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(canvas.getByRole("tab", { name: "General" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(canvas.getByRole("combobox", { name: "Language" })).toBeDisabled();
    expect(
      canvas.getByRole("textbox", { name: "NTP Server (hostname or IP)" }),
    ).toBeDisabled();
    expect(
      canvas.getByRole("switch", { name: "Automatic Time Sync" }),
    ).toBeDisabled();
    expect(canvas.queryByText("Could not load settings.")).toBeNull();
    expect(canvas.queryByText("Could not save this setting.")).toBeNull();

    await userEvent.click(canvas.getByRole("tab", { name: "Power" }));
    await waitFor(() =>
      expect(canvas.getByRole("tab", { name: "Power" })).toHaveAttribute(
        "aria-selected",
        "true",
      ),
    );
    expect(
      await canvas.findByRole("textbox", {
        name: "Auto Suspend (minutes, 0 = never)",
      }),
    ).toBeDisabled();
    await settle();
  },
};

const now = Date.now();
const ago = (minutes: number) => new Date(now - minutes * 60_000).toISOString();

function otaStatus(overrides: Partial<OtaBuildStatus>): OtaBuildStatus {
  return {
    state: "none",
    runId: 0,
    stepsDone: 0,
    stepsTotal: 0,
    started: "",
    finished: "",
    reason: "skipped",
    ...overrides,
  };
}

const otaPull: OtaPullRequest = {
  number: 431,
  title: "feat(companion): trigger OTA updates from the browser",
  author: "OGKevin",
  fork: false,
  draft: false,
  state: "open",
  updated: ago(4),
  headSha: "a1b2c3d",
  description:
    "Adds the Companion OTA page.\n\n- Lists recent pull requests with their Build status\n- Hands the install off to the device",
  url: "https://github.com/OGKevin/cadmus/pull/431",
  status: otaStatus({ state: "ready", runId: 12, finished: ago(52) }),
};

const otaOverview: OtaOverview = {
  installedVersion: "v0.12.0-31-gbead123",
  signedIn: false,
  stable: { tag: "v0.13.0", comparison: "newer" },
  mainBranch: null,
};

const otaSignedIn = {
  state: "signedIn" as const,
  userCode: "",
  verificationUri: "",
  expiresAt: "",
  message: "",
};

let otaStarted = false;
let otaApproved = false;

const startSignIn = fn(async () => {
  otaStarted = true;
  return {
    state: "pending" as const,
    userCode: "WDJB-MJHT",
    verificationUri: "https://github.com/login/device",
    expiresAt: new Date(Date.now() + 14 * 60_000).toISOString(),
    message: "",
  };
});

const getSignIn = fn(async () => {
  if (!otaStarted) {
    return {
      state: "signedOut" as const,
      userCode: "",
      verificationUri: "",
      expiresAt: "",
      message: "",
    };
  }
  otaApproved = true;
  return otaSignedIn;
});

const install = fn(async () => ({
  result: "ok" as const,
  requiredBytes: 0,
  availableBytes: 0,
}));

function otaStoryApi(): CompanionOtaApi {
  otaStarted = false;
  otaApproved = false;
  return {
    getOverview: async () => ({
      ...otaOverview,
      signedIn: otaApproved,
      mainBranch: otaApproved
        ? {
            headSha: "c0ffee1",
            commit: "Merge #427: faster cover thumbnails",
            status: otaStatus({
              state: "ready",
              runId: 9,
              finished: ago(30),
            }),
            latestReady: null,
          }
        : null,
    }),
    listPullRequests: async () => ({
      pullRequests: [otaPull],
      hasMore: false,
    }),
    getBuildStatus: async () => otaPull.status,
    getPullRequest: async (_token, number) => {
      if (number !== otaPull.number) {
        throw Object.assign(new Error("not found"), {
          code: "not_found",
          status: 404,
        });
      }
      return {
        ...otaPull,
        status: otaStatus({ state: "unspecified", reason: "unspecified" }),
      };
    },
    startSignIn,
    getSignIn,
    install,
  };
}

async function openOtaPullRequest(canvasElement: HTMLElement) {
  const canvas = within(canvasElement);
  const row = canvas.queryByRole("button", { name: /#431/ });
  if (row) {
    await userEvent.click(row);
    return;
  }
  const link = await canvas.findByRole("link", { name: /#431/ });
  const card = link.closest("li");
  if (!card) throw new Error("pull request card is not in a list item");
  await userEvent.click(within(card).getByRole("button", { name: "Install" }));
}

export const Ota: Story = {
  args: {
    token: "123456",
    view: "ota",
    status: {
      version: "v0.12.0-31-gbead123",
      hostname,
      locale: "en",
    },
  },
  render: (args) => <CompanionPage {...args} otaApi={otaStoryApi()} />,
  play: async ({ canvasElement }) => {
    startSignIn.mockClear();
    getSignIn.mockClear();
    install.mockClear();
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Sign in to GitHub" }),
    );
    expect(await canvas.findByText("WDJB-MJHT")).toBeVisible();
    await expect(startSignIn).toHaveBeenCalledOnce();
    await expect(startSignIn).toHaveBeenCalledWith("123456");
    await canvas.findByRole(
      "heading",
      { name: "Pull requests" },
      { timeout: 8_000 },
    );
    expect(
      await canvas.findByRole("heading", { name: "Main branch" }),
    ).toBeVisible();
    expect(getSignIn.mock.calls.length).toBeGreaterThanOrEqual(1);
    await openOtaPullRequest(canvasElement);
    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByRole("heading", { name: "Install PR #431 Build?" }),
    ).toBeVisible();
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Install and hand off" }),
    );
    expect(await screen.findByText("Continue on your device")).toBeVisible();
    expect(
      screen.getByText(
        "Your device is installing the PR #431 Build. Companion has stopped; follow the progress, or cancel, on the device. It reboots when the update is done.",
      ),
    ).toBeVisible();
    await expect(install).toHaveBeenCalledOnce();
    await expect(install).toHaveBeenCalledWith("123456", {
      kind: "pullRequest",
      number: 431,
      runId: 12,
      headSha: "a1b2c3d",
    });
  },
};
