import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import { screen, userEvent, within } from "storybook/test";
import type { ComponentProps } from "react";
import type {
  OtaBuildStatus,
  OtaMainBranch,
  OtaOverview,
  OtaPullRequest,
} from "@/lib/companion";
import { CompanionOta, type CompanionOtaApi } from "./index";

type Frame = "phone" | "desktop";
type Args = ComponentProps<typeof CompanionOta> & { frame: Frame };

const now = Date.now();
const ago = (minutes: number) => new Date(now - minutes * 60_000).toISOString();
const ahead = (minutes: number) =>
  new Date(now + minutes * 60_000).toISOString();

function status(overrides: Partial<OtaBuildStatus>): OtaBuildStatus {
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

function pullRequest(
  overrides: Partial<OtaPullRequest> & { number: number; title: string },
): OtaPullRequest {
  return {
    author: "OGKevin",
    fork: false,
    draft: false,
    state: "open",
    updated: ago(60),
    headSha: "a1b2c3d",
    description: "A change.",
    url: `https://github.com/OGKevin/cadmus/pull/${overrides.number}`,
    status: status({ state: "ready", runId: 1, finished: ago(50) }),
    ...overrides,
  };
}

const pulls: OtaPullRequest[] = [
  pullRequest({
    number: 432,
    title: "chore(deps): update rust crate tokio to 1.52",
    author: "renovate[bot]",
    updated: ago(1),
    headSha: "f00dbab",
    description: "Renovate update.",
    status: status({ reason: "waiting" }),
  }),
  pullRequest({
    number: 431,
    title: "feat(companion): trigger OTA updates from the browser",
    draft: true,
    updated: ago(4),
    description:
      "Adds the Companion OTA page.\n\n- Lists recent pull requests with their Build status\n- Hands the install off to the device\n- GitHub sign-in from the browser",
    status: status({
      state: "building",
      stepsDone: 11,
      stepsTotal: 18,
      started: ago(9),
    }),
  }),
  pullRequest({
    number: 428,
    title: "fix(suspend): keep Wi-Fi lease across Soft suspend",
    updated: ago(60),
    headSha: "e4f5a6b",
    description:
      "Wi-Fi dropped after Soft suspend while an import was running. The lease now survives the nap.",
    status: status({ state: "ready", runId: 12, finished: ago(52) }),
  }),
  pullRequest({
    number: 425,
    title: "Add Dutch hyphenation patterns",
    author: "reader-nl",
    fork: true,
    updated: ago(180),
    headSha: "77c0de1",
    description:
      "Adds nl hyphenation patterns and wires them into the language picker. Tested on a Clara HD.",
  }),
  pullRequest({
    number: 422,
    title: "refactor(ota): headless install runner",
    updated: ago(300),
    headSha: "0badf00",
    description: "Moves run_ota_download out of OtaView.",
    status: status({ state: "failed", finished: ago(300) }),
  }),
  pullRequest({
    number: 419,
    title: "docs: explain Companion OTA page",
    updated: ago(1_440),
    headSha: "d0c5d0c",
    description: "Docs only.",
  }),
  pullRequest({
    number: 402,
    title: "feat(reader): two-page spread in landscape",
    author: "someone-else",
    fork: true,
    draft: true,
    updated: ago(86_400),
    headSha: "5ca1ab1",
    description: "Experimental spread layout.",
    status: status({ reason: "expired" }),
  }),
];

const morePulls: OtaPullRequest[] = Array.from({ length: 12 }, (_, index) =>
  pullRequest({
    number: 390 - index,
    title: `Older pull request ${390 - index}`,
    updated: ago((index + 3) * 1_440),
    headSha: `abc${index}def`,
    description: "Older change.",
  }),
);

const main: OtaMainBranch = {
  headSha: "c0ffee1a2b3c4d5e6f708192a3b4c5d6e7f80912",
  commit: "Merge #427: faster cover thumbnails",
  status: status({
    state: "building",
    stepsDone: 6,
    stepsTotal: 18,
    started: ago(4),
  }),
  latestReady: {
    runId: 88,
    headSha: "bead1234f00dfeedface0123456789abcdef0123",
    finished: ago(120),
  },
};

const signedInOverview: OtaOverview = {
  installedVersion: "v0.12.0-31-gbead123",
  signedIn: true,
  stable: { tag: "v0.13.0", comparison: "newer" },
  mainBranch: main,
};

const signedOutOverview: OtaOverview = {
  ...signedInOverview,
  signedIn: false,
  mainBranch: null,
};

const signedOutSignIn = {
  state: "signedOut" as const,
  userCode: "",
  verificationUri: "",
  expiresAt: "",
  message: "",
};

const pendingSignIn = {
  state: "pending" as const,
  userCode: "WDJB-MJHT",
  verificationUri: "https://github.com/login/device",
  expiresAt: ahead(14),
  message: "",
};

const notFound = Object.assign(new Error("not found"), {
  code: "not_found",
  status: 404,
});

const knownPulls = [...pulls, ...morePulls];

const unresolved = status({ state: "unspecified", reason: "unspecified" });

function apiWith(overrides: Partial<CompanionOtaApi>): CompanionOtaApi {
  return {
    getOverview: async () => signedInOverview,
    listPullRequests: async (_token, page) =>
      page === 1
        ? {
            pullRequests: pulls.map((pr) => ({ ...pr, status: unresolved })),
            hasMore: true,
          }
        : {
            pullRequests: morePulls.map((pr) => ({
              ...pr,
              status: unresolved,
            })),
            hasMore: false,
          },
    getBuildStatus: async (_token, number) => {
      const found = knownPulls.find((pr) => pr.number === number);
      if (!found) throw notFound;
      return found.status;
    },
    getPullRequest: async (_token, number) => {
      const found = knownPulls.find((pr) => pr.number === number);
      if (!found) throw notFound;
      return { ...found, status: unresolved };
    },
    startSignIn: async () => pendingSignIn,
    getSignIn: async () => signedOutSignIn,
    install: async () => ({
      result: "ok",
      requiredBytes: 0,
      availableBytes: 0,
    }),
    ...overrides,
  };
}

const signedOutApi = apiWith({ getOverview: async () => signedOutOverview });
const signingInApi = apiWith({
  getOverview: async () => signedOutOverview,
  getSignIn: async () => pendingSignIn,
});

const withFrame: Decorator = (Story, context) =>
  context.args.frame === "desktop" ? (
    <div className="mx-auto max-w-[1280px] overflow-hidden rounded-xl border border-kumo-line">
      <div className="flex items-center gap-2 border-b border-kumo-line bg-kumo-tint px-4 py-2">
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="ml-3 flex-1 rounded-md bg-kumo-base px-3 py-1 text-xs text-kumo-subtle">
          http://cadmus.local/en/companion/#ota
        </span>
      </div>
      <div className="p-8">
        <Story />
      </div>
    </div>
  ) : (
    <div className="mx-auto max-w-[400px] rounded-[2.5rem] border-8 border-kumo-fill p-4">
      <Story />
    </div>
  );

const meta: Meta<Args> = {
  title: "Components/CompanionOta",
  component: CompanionOta,
  decorators: [withFrame],
  render: (args) => <CompanionOta token={args.token} api={args.api} />,
  args: {
    frame: "phone",
    token: "123456",
    api: apiWith({}),
  },
  argTypes: {
    frame: { control: "inline-radio", options: ["phone", "desktop"] },
    api: { control: false },
  },
};

export default meta;
type Story = StoryObj<Args>;

const desktop = { frame: "desktop" } as const;

async function openCompactPr(canvasElement: HTMLElement, number: number) {
  const canvas = within(canvasElement);
  await userEvent.click(
    await canvas.findByRole("button", { name: new RegExp(`#${number}`) }),
  );
}

async function openCardPr(canvasElement: HTMLElement, number: number) {
  const canvas = within(canvasElement);
  const link = await canvas.findByRole("link", {
    name: new RegExp(`#${number}`),
  });
  const card = link.closest("li");
  if (!card) throw new Error("pull request card is not in a list item");
  await userEvent.click(within(card).getByRole("button", { name: "Install" }));
}

async function confirmOnDevice() {
  await userEvent.click(
    await screen.findByRole("button", { name: "Install and hand off" }),
  );
  await screen.findByText("Continue on your device");
}

export const SignedOut: Story = { args: { api: signedOutApi } };

export const SigningIn: Story = { args: { api: signingInApi } };

export const SignInRejected: Story = {
  args: {
    api: apiWith({
      getOverview: async () => {
        throw Object.assign(new Error("GitHub sign-in failed"), {
          code: "failed_precondition",
          status: 400,
        });
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(/GitHub sign-in is needed again/);
    await canvas.findByRole("button", { name: "Sign in to GitHub" });
  },
};

export const Loading: Story = {
  args: { api: apiWith({ getOverview: () => new Promise(() => {}) }) },
};

export const List: Story = {};

export const ListStatusLoading: Story = {
  args: { api: apiWith({ getBuildStatus: () => new Promise(() => {}) }) },
};

export const ListCards: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole("button", { name: "Cards" }));
    await canvas.findByRole("link", { name: /#428/ });
  },
};

export const StableUpToDate: Story = {
  args: {
    api: apiWith({
      getOverview: async () => ({
        ...signedOutOverview,
        stable: { tag: "v0.13.0", comparison: "equal" },
      }),
    }),
  },
};

export const FindMissing: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: /#428/ });
    await userEvent.type(
      canvas.getByLabelText("Pull request number, for example 412"),
      "999",
    );
    await userEvent.click(canvas.getByRole("button", { name: "Find" }));
    await canvas.findByText("No pull request exists with that number.");
  },
};

export const LoadMore: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Load 10 more" }),
    );
    await canvas.findByText(/Older pull request 390/);
  },
};

export const ConfirmPullRequest: Story = {
  play: async ({ canvasElement }) => {
    await openCompactPr(canvasElement, 428);
    await screen.findByRole("button", { name: "Install and hand off" });
  },
};

export const ConfirmForkPullRequest: Story = {
  play: async ({ canvasElement }) => {
    await openCompactPr(canvasElement, 425);
    await screen.findByText(/comes from @reader-nl's fork/);
  },
};

export const ConfirmMainBranch: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Install bead123" }),
    );
    await screen.findByRole("button", { name: "Install and hand off" });
  },
};

export const HandedOff: Story = {
  play: async ({ canvasElement }) => {
    await openCompactPr(canvasElement, 428);
    await confirmOnDevice();
  },
};

export const InstallFailed: Story = {
  args: {
    api: apiWith({
      install: async () => ({
        result: "batteryTooLow",
        requiredBytes: 0,
        availableBytes: 0,
      }),
    }),
  },
  play: async ({ canvasElement }) => {
    await openCompactPr(canvasElement, 428);
    await userEvent.click(
      await screen.findByRole("button", { name: "Install and hand off" }),
    );
    await screen.findByText(/The battery is too low/);
  },
};

export const DesktopSignedOut: Story = {
  args: { ...desktop, api: signedOutApi },
};

export const DesktopSigningIn: Story = {
  args: { ...desktop, api: signingInApi },
};

export const DesktopList: Story = {
  args: desktop,
};

export const DesktopListCards: Story = {
  args: desktop,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole("button", { name: "Cards" }));
    await canvas.findByRole("link", { name: /#428/ });
  },
};

export const DesktopConfirmFork: Story = {
  args: desktop,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole("button", { name: "Cards" }));
    await openCardPr(canvasElement, 425);
    await screen.findByText(/comes from @reader-nl's fork/);
  },
};

export const DesktopHandedOff: Story = {
  args: desktop,
  play: async ({ canvasElement }) => {
    await openCompactPr(canvasElement, 428);
    await confirmOnDevice();
  },
};
