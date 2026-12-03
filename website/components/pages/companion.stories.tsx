import type { ComponentProps } from "react";
import { useState } from "react";
import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import {
  clearAllMocks,
  expect,
  fn,
  screen,
  userEvent,
  waitFor,
  within,
} from "storybook/test";
import type {
  CompanionEvent,
  CompanionStatus,
  OtaBuildStatus,
  OtaOverview,
  OtaPullRequest,
} from "@/lib/companion";
import type { CompanionOtaApi } from "@/components/companion-ota/index";
import type { CompanionConnectionApi } from "@/components/companion-connection/index";
import { categoriesFixture as fixture } from "@/components/pages/companion.fixtures";
import { CompanionPage, CompanionQuery } from "./companion";
import { TOKEN_KEY } from "@/lib/companion-token";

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
  play: ({ canvasElement }) => handOffPullRequest(canvasElement),
};

const deviceStatus: CompanionStatus = {
  version: "v0.12.0",
  hostname: "cadmus-01a15843796a7710ada3dcc67bba96aa",
  locale: "en",
};
const statusEvent: CompanionEvent = { kind: "status", status: deviceStatus };

const unauthorized = async (): Promise<never> => {
  throw Object.assign(new Error("Token rejected"), { status: 401 });
};
const unauthorizedOtaApi: CompanionOtaApi = {
  getOverview: unauthorized,
  listPullRequests: unauthorized,
  getBuildStatus: unauthorized,
  getPullRequest: unauthorized,
  startSignIn: unauthorized,
  getSignIn: unauthorized,
  install: unauthorized,
};

const stoppedMessage =
  "Companion stopped on the device. Start it again to continue.";
const sleepMessage = "The device is asleep. Wake it to continue.";
const pinLockoutMessage =
  "The PIN is locked after too many wrong tries. Unlock the device to continue.";
const usbShareMessage =
  "The device is shared over USB. Disconnect USB to continue.";
const lostMessage = "The device cannot be reached. Reconnecting…";
const pinPrompt = "Enter the 6-digit code shown on your e-reader.";
const pinInvalidMessage = "That code was not accepted. Try again.";
const instructionsMessage =
  "Turn Companion on, then open the address shown on your e-reader.";

type Attempt = { events: CompanionEvent[]; closes?: boolean; fails?: boolean };
type Frame = "phone" | "desktop";
type ConnectionArgs = Omit<
  ComponentProps<typeof CompanionPage>,
  "connection" | "otaApi"
> & {
  attempts: Attempt[];
  validPin?: string;
  onWatch?: () => void;
  onCheckPin?: (token: string) => void;
  otaApi?: () => CompanionOtaApi;
  frame: Frame;
};
type ConnectionStory = StoryObj<ConnectionArgs>;

const withFrame: Decorator = (Story, context) =>
  context.args.frame === "desktop" ? (
    <div className="mx-auto h-[760px] max-w-[1280px] overflow-hidden rounded-xl border border-kumo-line">
      <Story />
    </div>
  ) : (
    <div className="mx-auto h-[760px] max-w-[400px] overflow-hidden rounded-[2.5rem] border-8 border-kumo-fill">
      <Story />
    </div>
  );

function scriptedConnection(
  attempts: Attempt[],
  validPin?: string,
  onWatch?: () => void,
  onCheckPin?: (token: string) => void,
): CompanionConnectionApi {
  let next = 0;
  return {
    watch(onEvent, signal) {
      onWatch?.();
      const attempt = attempts[next];
      next += 1;
      const { promise, resolve, reject } = Promise.withResolvers<void>();
      for (const event of attempt?.events ?? []) onEvent(event);
      if (attempt?.fails) reject(new Error("unreachable"));
      else if (attempt?.closes) resolve();
      else signal?.addEventListener("abort", () => resolve());
      return promise;
    },
    async checkPin(token) {
      onCheckPin?.(token);
      if (validPin !== undefined && token !== validPin) {
        throw Object.assign(new Error("Wrong PIN"), { status: 401 });
      }
    },
  };
}

function ConnectedPage({
  attempts,
  validPin,
  otaApi,
  token: initialToken,
  categories,
  view,
  onWatch,
  onCheckPin,
}: ConnectionArgs) {
  const [connection] = useState(() =>
    scriptedConnection(attempts, validPin, onWatch, onCheckPin),
  );
  const [ota] = useState(() => otaApi?.());
  const [token, setToken] = useState(initialToken);
  return (
    <CompanionPage
      token={token}
      categories={categories}
      view={view}
      otaApi={ota}
      connection={connection}
      onToken={setToken}
    />
  );
}

function connectionStory(
  args: Partial<ConnectionArgs>,
  play?: ConnectionStory["play"],
): ConnectionStory {
  return {
    args: {
      frame: "phone",
      token: "123456",
      view: "home",
      attempts: [],
      ...args,
    },
    decorators: [withFrame],
    render: (props) => <ConnectedPage {...props} />,
    play,
  };
}

function TabPage({
  attempts,
  validPin,
  onWatch,
  onCheckPin,
  categories,
  view,
}: ConnectionArgs) {
  const [connection] = useState(() =>
    scriptedConnection(attempts, validPin, onWatch, onCheckPin),
  );
  return (
    <CompanionQuery
      connection={connection}
      categories={categories}
      view={view}
    />
  );
}

function tabStory(
  args: Partial<ConnectionArgs>,
  play?: ConnectionStory["play"],
): ConnectionStory {
  return {
    ...connectionStory(args, play),
    render: (props) => <TabPage {...props} />,
  };
}

/** Simulates another tab writing the PIN, then fires the event this tab receives. */
function otherTabChanges(newValue: string | null, oldValue: string | null) {
  if (newValue === null) window.localStorage.removeItem(TOKEN_KEY);
  else window.localStorage.setItem(TOKEN_KEY, newValue);
  window.dispatchEvent(
    new StorageEvent("storage", { key: TOKEN_KEY, newValue, oldValue }),
  );
}

function overlayPlay(message: string): ConnectionStory["play"] {
  return async ({ canvasElement }) => {
    await within(canvasElement).findByText(message);
  };
}

async function handOffPullRequest(canvasElement: HTMLElement) {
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
}

export const ConnectionConnecting = connectionStory({ attempts: [] });

export const ConnectionStopped = connectionStory(
  {
    attempts: [
      { events: [statusEvent, { kind: "goodbye", reason: "stopped" }] },
    ],
  },
  overlayPlay(stoppedMessage),
);

export const ConnectionSleep = connectionStory(
  {
    attempts: [{ events: [statusEvent, { kind: "goodbye", reason: "sleep" }] }],
  },
  overlayPlay(sleepMessage),
);

export const ConnectionPinLockout = connectionStory(
  {
    attempts: [
      { events: [statusEvent, { kind: "goodbye", reason: "pinLockout" }] },
    ],
  },
  overlayPlay(pinLockoutMessage),
);

export const ConnectionUsbShare = connectionStory(
  {
    attempts: [
      { events: [statusEvent, { kind: "goodbye", reason: "usbShare" }] },
    ],
  },
  overlayPlay(usbShareMessage),
);

export const ConnectionLost = connectionStory(
  { attempts: [{ events: [statusEvent], closes: true }] },
  overlayPlay(lostMessage),
);

export const ConnectionReconnect = connectionStory(
  {
    attempts: [
      { events: [statusEvent, { kind: "goodbye", reason: "sleep" }] },
      { events: [statusEvent] },
    ],
  },
  async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(sleepMessage);
    await waitFor(() => expect(canvas.queryByText(sleepMessage)).toBeNull(), {
      timeout: 5_000,
    });
  },
);

export const ConnectionPinOverlay = connectionStory(
  {
    attempts: [{ events: [statusEvent] }],
    validPin: "654321",
    categories: fixture,
    view: "settings",
  },
  async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(pinInvalidMessage);
    const input = canvas.getByRole("textbox", { name: pinPrompt });
    await userEvent.type(input, "654321");
    await userEvent.click(canvas.getByRole("button", { name: "Continue" }));
    await waitFor(
      () => expect(canvas.queryByText(pinInvalidMessage)).toBeNull(),
      { timeout: 5_000 },
    );
  },
);

export const ConnectionPinOverlayOta = connectionStory(
  {
    attempts: [{ events: [statusEvent] }],
    validPin: "654321",
    view: "ota",
    otaApi: () => unauthorizedOtaApi,
  },
  async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(pinInvalidMessage);
    expect(
      canvas.queryByRole("button", { name: "Sign in to GitHub" }),
    ).toBeNull();
  },
);

export const ConnectionRejectedPinReconnects = connectionStory(
  {
    attempts: [
      { events: [statusEvent], closes: true },
      { events: [statusEvent], closes: true },
      { events: [statusEvent] },
    ],
    validPin: "654321",
    categories: fixture,
    view: "settings",
    onWatch: fn(),
    onCheckPin: fn(),
  },
  async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(pinInvalidMessage);
    await waitFor(() => expect(args.onWatch).toHaveBeenCalledTimes(3), {
      timeout: 10_000,
    });
    await canvas.findByText(pinInvalidMessage);
    expect(args.onCheckPin).toHaveBeenCalledTimes(1);
  },
);

export const ConnectionTabRemovesPin = tabStory(
  {
    attempts: [{ events: [statusEvent] }],
    validPin: "654321",
    categories: fixture,
    view: "settings",
    onCheckPin: fn(),
  },
  async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    otherTabChanges("654321", null);
    await waitFor(() => expect(args.onCheckPin).toHaveBeenCalledWith("654321"));
    clearAllMocks();
    otherTabChanges(null, "654321");
    await canvas.findByText(pinInvalidMessage);
    expect(args.onCheckPin).not.toHaveBeenCalled();
  },
);

export const ConnectionTabStoresNewPin = tabStory(
  {
    attempts: [{ events: [statusEvent] }],
    validPin: "654321",
    categories: fixture,
    view: "settings",
    onCheckPin: fn(),
  },
  async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    otherTabChanges("123456", null);
    await canvas.findByText(pinInvalidMessage);
    clearAllMocks();
    otherTabChanges("654321", "123456");
    await waitFor(
      () => expect(canvas.queryByText(pinInvalidMessage)).toBeNull(),
      { timeout: 5_000 },
    );
    expect(args.onCheckPin).toHaveBeenCalledTimes(1);
    expect(args.onCheckPin).toHaveBeenCalledWith("654321");
  },
);

export const ConnectionHandedOff = connectionStory(
  {
    attempts: [
      { events: [statusEvent, { kind: "goodbye", reason: "otaHandOff" }] },
    ],
    view: "ota",
    otaApi: otaStoryApi,
  },
  async ({ canvasElement }) => {
    await handOffPullRequest(canvasElement);
    expect(within(canvasElement).queryByText(lostMessage)).toBeNull();
  },
);

export const ConnectionNoDevice = connectionStory(
  { attempts: [{ events: [], fails: true }] },
  async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(instructionsMessage);
    expect(canvas.queryByText(lostMessage)).toBeNull();
  },
);

export const ConnectionNoDeviceThenDevice = connectionStory(
  { attempts: [{ events: [], fails: true }, { events: [statusEvent] }] },
  async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(instructionsMessage);
    await waitFor(
      () => expect(canvas.queryByText(instructionsMessage)).toBeNull(),
      { timeout: 5_000 },
    );
    expect(canvas.queryByText(lostMessage)).toBeNull();
  },
);
