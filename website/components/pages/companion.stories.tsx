import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { screen, userEvent, within } from "storybook/test";
import type {
  Category,
  OtaBuildStatus,
  OtaOverview,
  OtaPullRequest,
} from "@/lib/companion";
import type { CompanionOtaApi } from "@/components/companion-ota/index";
import { CompanionPage } from "./companion";

const fixture: Category[] = [
  {
    id: "reading",
    label: "Reading",
    settings: [
      {
        id: "page-turn",
        protoId: { kind: "SETTING_IDENTITY_KIND_PAGE_TURN" },
        label: "Show page turns",
        kind: "toggle",
        toggle: true,
      },
      {
        id: "theme",
        protoId: { kind: "SETTING_IDENTITY_KIND_THEME" },
        label: "Theme",
        kind: "choice",
        choice: {
          selected: "light",
          options: [
            { id: "light", label: "Light" },
            { id: "dark", label: "Dark" },
          ],
        },
      },
      {
        id: "device-name",
        protoId: { kind: "SETTING_IDENTITY_KIND_DEVICE_NAME" },
        label: "Device name",
        kind: "text",
        mode: "text",
        text: "Cadmus",
      },
    ],
  },
  {
    id: "display",
    label: "Display",
    settings: [
      {
        id: "frontlight",
        protoId: { kind: "SETTING_IDENTITY_KIND_FRONTLIGHT" },
        label: "Frontlight",
        kind: "toggle",
        toggle: false,
      },
    ],
  },
];

const meta: Meta<typeof CompanionPage> = {
  title: "Pages/Companion",
  component: CompanionPage,
  parameters: { layout: "fullscreen", pageChrome: true, siteHeader: false },
};

export default meta;
type Story = StoryObj<typeof CompanionPage>;

export const Instructions: Story = {};

export const Home: Story = {
  args: {
    token: "123456",
    status: {
      version: "v0.12.0",
      hostname: "cadmus-01a15843796a7710ada3dcc67bba96aa",
      locale: "en",
    },
  },
};

export const Editor: Story = {
  args: { categories: fixture, view: "settings" },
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

function otaStoryApi(): CompanionOtaApi {
  let started = false;
  let approved = false;
  return {
    getOverview: async () => ({
      ...otaOverview,
      signedIn: approved,
      mainBranch: approved
        ? {
            headSha: "c0ffee1",
            commit: "Merge #427: faster cover thumbnails",
            status: otaStatus({ state: "ready", runId: 9, finished: ago(30) }),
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
    startSignIn: async () => {
      started = true;
      return {
        state: "pending",
        userCode: "WDJB-MJHT",
        verificationUri: "https://github.com/login/device",
        expiresAt: new Date(Date.now() + 14 * 60_000).toISOString(),
        message: "",
      };
    },
    getSignIn: async () => {
      if (!started) {
        return {
          state: "signedOut",
          userCode: "",
          verificationUri: "",
          expiresAt: "",
          message: "",
        };
      }
      approved = true;
      return otaSignedIn;
    },
    install: async () => ({
      result: "ok",
      requiredBytes: 0,
      availableBytes: 0,
    }),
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
      hostname: "cadmus-01a15843796a7710ada3dcc67bba96aa",
      locale: "en",
    },
  },
  render: (args) => <CompanionPage {...args} otaApi={otaStoryApi()} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Sign in to GitHub" }),
    );
    await canvas.findByRole(
      "heading",
      { name: "Pull requests" },
      { timeout: 8_000 },
    );
    await openOtaPullRequest(canvasElement);
    await userEvent.click(
      await screen.findByRole("button", { name: "Install and hand off" }),
    );
    await screen.findByText("Continue on your device");
  },
};
