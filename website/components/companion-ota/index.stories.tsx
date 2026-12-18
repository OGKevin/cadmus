import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, screen, userEvent, waitFor, within } from "storybook/test";
import type { ComponentProps } from "react";
import type {
  OtaBuildStatus,
  OtaInstallTarget,
  OtaMainBranch,
  OtaOverview,
  OtaPullRequest,
} from "@/lib/companion";
import { inDialog, settle } from "@/lib/story-test";
import { CompanionOta, type CompanionOtaApi } from "./index";

type Frame = "phone" | "desktop";
type Args = ComponentProps<typeof CompanionOta> & {
  frame: Frame;
  api: CompanionOtaApi;
};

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
    status: status({ reason: "skipped" }),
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

function spyApi(overrides: Partial<CompanionOtaApi> = {}) {
  const api = apiWith(overrides);
  return {
    getOverview: fn((token: string) => api.getOverview(token)),
    listPullRequests: fn((token: string, page: number) =>
      api.listPullRequests(token, page),
    ),
    getBuildStatus: fn(
      (token: string, number: number, headSha: string, force: boolean) =>
        api.getBuildStatus(token, number, headSha, force),
    ),
    getPullRequest: fn((token: string, number: number) =>
      api.getPullRequest(token, number),
    ),
    startSignIn: fn((token: string) => api.startSignIn(token)),
    getSignIn: fn((token: string) => api.getSignIn(token)),
    install: fn((token: string, target: OtaInstallTarget) =>
      api.install(token, target),
    ),
  };
}

const signedOutApi = () =>
  spyApi({ getOverview: async () => signedOutOverview });

function signingInApi() {
  let started = false;
  return spyApi({
    getOverview: async () => signedOutOverview,
    startSignIn: async () => {
      started = true;
      return pendingSignIn;
    },
    getSignIn: async () => (started ? pendingSignIn : signedOutSignIn),
  });
}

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
  title: "Companion/OTA/Page",
  component: CompanionOta,
  decorators: [withFrame],
  render: (args) => <CompanionOta token={args.token} api={args.api} />,
  args: {
    frame: "desktop",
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

const phone = { frame: "phone" } as const;

async function openCompactPr(canvasElement: HTMLElement, number: number) {
  const canvas = within(canvasElement);
  await userEvent.click(
    await canvas.findByRole("button", { name: new RegExp(`#${number}`) }),
  );
}

async function cardFor(canvasElement: HTMLElement, number: number) {
  const canvas = within(canvasElement);
  const link = await canvas.findByRole("link", {
    name: new RegExp(`#${number}`),
  });
  const item = link.closest("li");
  if (!item) throw new Error("pull request card is not in a list item");
  return { link, item, card: within(item) };
}

async function openCardPr(canvasElement: HTMLElement, number: number) {
  const { card } = await cardFor(canvasElement, number);
  const button = card.getByRole("button", { name: "Install" });
  await waitFor(() => expect(button).toBeEnabled());
  await userEvent.click(button);
}

async function confirmOnDevice() {
  await userEvent.click(
    await screen.findByRole("button", { name: "Install and hand off" }),
  );
  await screen.findByText("Continue on your device");
}

function sectionFor(canvasElement: HTMLElement, title: string) {
  const heading = within(canvasElement).getByRole("heading", { name: title });
  const section = heading.closest("section");
  if (!section) throw new Error(`section ${title} not found`);
  return within(section);
}

export const SignedOut: Story = {
  args: { api: signedOutApi() },
  tags: ["visual"],
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Installed: v0.12.0-31-gbead123");
    await expect(
      canvas.getByRole("heading", { name: "Stable release" }),
    ).toBeVisible();
    await expect(canvas.getByText("v0.13.0")).toBeVisible();
    await expect(canvas.getByText("Update available")).toBeVisible();
    await expect(
      canvas.getByText("Newer than what is installed."),
    ).toBeVisible();
    await expect(canvas.getByText("No sign-in needed")).toBeVisible();
    const install = canvas.getByRole("button", { name: "Install" });
    await expect(install).toBeEnabled();
    await expect(
      canvas.queryByRole("heading", { name: "Main branch" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("heading", { name: "Pull requests" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.getByText(
        "Installing Main branch and pull request Builds needs a one-time GitHub sign-in. The Stable release does not.",
      ),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Sign in to GitHub" }),
    ).toBeVisible();
    await expect(args.api.getOverview).toHaveBeenCalledOnce();

    await userEvent.click(install);
    const dialog = await inDialog();
    await expect(
      dialog.getByText("Install Stable release v0.13.0?"),
    ).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Install and hand off" }),
    ).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    await expect(
      canvas.getByRole("button", { name: "Sign in to GitHub" }),
    ).toBeVisible();
    await settle();
  },
};

export const SigningIn: Story = {
  args: { api: signingInApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const start = await canvas.findByRole("button", {
      name: "Sign in to GitHub",
    });
    await userEvent.click(start);
    await expect(args.api.startSignIn).toHaveBeenCalledOnce();
    await expect(args.api.startSignIn).toHaveBeenCalledWith("123456");
    await canvas.findByText("WDJB-MJHT");
    await expect(canvas.getByText("WDJB-MJHT")).toBeVisible();
    await expect(
      canvas.getByText(
        "Copy the code, then approve Cadmus on GitHub. This page continues by itself once you approve.",
      ),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "Sign in to GitHub" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("heading", { name: "Main branch" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("heading", { name: "Pull requests" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.getByRole("button", { name: "Copy code and open GitHub" }),
    ).toBeVisible();
    await expect(
      canvas.getByText(
        /Waiting for approval · code expires in \d+ (minute|minutes)/,
      ),
    ).toBeVisible();

    const originalClipboard = Object.getOwnPropertyDescriptor(
      navigator,
      "clipboard",
    );
    const writeText = fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    });
    try {
      await userEvent.click(canvas.getByRole("button", { name: "Copy" }));
      await waitFor(() =>
        expect(canvas.getByRole("button", { name: "Copied" })).toBeVisible(),
      );
      await waitFor(() => expect(writeText).toHaveBeenCalledWith("WDJB-MJHT"));
    } finally {
      if (originalClipboard) {
        Object.defineProperty(navigator, "clipboard", originalClipboard);
      } else {
        Reflect.deleteProperty(navigator, "clipboard");
      }
    }
  },
};

export const SignInRejected: Story = {
  args: {
    api: spyApi({
      getOverview: async () => {
        throw Object.assign(new Error("GitHub sign-in failed"), {
          code: "failed_precondition",
          status: 400,
        });
      },
    }),
  },
  tags: ["visual"],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(
      "GitHub sign-in is needed again. Sign in to load the Main branch and pull requests.",
    );
    await expect(
      canvas.getByRole("button", { name: "Sign in again" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("heading", { name: "Stable release" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("heading", { name: "Main branch" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("heading", { name: "Pull requests" }),
    ).not.toBeInTheDocument();
    await expect(canvas.queryByText(/^Installed:/)).not.toBeInTheDocument();
    await settle();
  },
};

export const Loading: Story = {
  args: { api: spyApi({ getOverview: () => new Promise(() => {}) }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByLabelText("Loading.")).toBeVisible();
    await expect(
      canvas.queryByText("Could not load OTA updates."),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("heading", { name: "Stable release" }),
    ).not.toBeInTheDocument();
    await expect(canvas.queryByText("Pull requests")).not.toBeInTheDocument();
  },
};

export const List: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Installed: v0.12.0-31-gbead123");
    await expect(
      canvas.getByRole("heading", { name: "Stable release" }),
    ).toBeVisible();
    await expect(canvas.getByText("v0.13.0")).toBeVisible();
    await expect(canvas.getByText("Update available")).toBeVisible();
    await expect(
      canvas.getByRole("heading", { name: "Main branch" }),
    ).toBeVisible();
    const main = sectionFor(canvasElement, "Main branch");
    await expect(
      main.getByText("Merge #427: faster cover thumbnails"),
    ).toBeVisible();
    await expect(main.getByText("Building")).toBeVisible();
    const progress = main.getByRole("progressbar");
    await expect(progress).toHaveAttribute("aria-valuenow", "6");
    await expect(progress).toHaveAttribute("aria-valuemax", "18");
    await expect(
      main.getByText(/Latest ready Build: bead123, built .* ago\./),
    ).toBeVisible();
    await expect(
      canvas.getByRole("heading", { name: "Pull requests" }),
    ).toBeVisible();

    const rowButtons = await canvas.findAllByRole("button", {
      name: /^#\d+/,
    });
    await expect(rowButtons).toHaveLength(7);
    for (const number of [432, 431, 428, 425, 422, 419, 402]) {
      await expect(
        canvas.getByRole("button", { name: new RegExp(`#${number}`) }),
      ).toBeVisible();
    }
    const row = (number: number) =>
      canvas.getByRole("button", { name: new RegExp(`#${number}`) });

    await waitFor(() =>
      expect(within(row(432)).getByText("Waiting to build")).toBeVisible(),
    );
    await waitFor(() =>
      expect(within(row(431)).getByText("Building")).toBeVisible(),
    );
    await expect(within(row(431)).getByText("Draft")).toBeVisible();
    await waitFor(() =>
      expect(within(row(428)).getByText("Ready")).toBeVisible(),
    );
    await waitFor(() =>
      expect(within(row(425)).getByText("Fork")).toBeVisible(),
    );
    await waitFor(() =>
      expect(within(row(425)).getByText("Ready")).toBeVisible(),
    );
    await waitFor(() =>
      expect(within(row(422)).getByText("Build failed")).toBeVisible(),
    );
    await waitFor(() =>
      expect(within(row(419)).getByText("No build")).toBeVisible(),
    );
    await waitFor(() =>
      expect(within(row(402)).getByText("Build expired")).toBeVisible(),
    );
    await expect(within(row(402)).getByText("Draft")).toBeVisible();
    await expect(within(row(402)).getByText("Fork")).toBeVisible();

    await expect(
      canvas.getByRole("button", { name: "Load 10 more" }),
    ).toBeVisible();
    await expect(
      canvas.queryByText("No more open pull requests."),
    ).not.toBeInTheDocument();
    await expect(
      canvas.getByRole("button", { name: "Compact rows" }),
    ).toHaveAttribute("aria-pressed", "true");
    await expect(canvas.getByRole("button", { name: "Cards" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    await expect(canvas.getByRole("button", { name: "Refresh" })).toBeEnabled();
    await expect(
      canvas.getByLabelText("Pull request number, for example 412"),
    ).toBeVisible();
    await expect(args.api.getOverview).toHaveBeenCalledOnce();
    await expect(args.api.listPullRequests).toHaveBeenCalledOnce();
    await expect(args.api.listPullRequests).toHaveBeenCalledWith("123456", 1);
  },
};

export const ListStatusLoading: Story = {
  args: {
    api: spyApi({ getBuildStatus: () => new Promise(() => {}) }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: /#428/ });
    await expect(canvas.getAllByText("Checking build")).toHaveLength(7);
    await expect(canvas.queryByText("Ready")).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: /#428/ }));
    const dialog = await inDialog();
    await expect(dialog.getByText("PR #428")).toBeVisible();
    await expect(dialog.getByText("PR #428 Build")).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Close" })).toBeVisible();
    await expect(
      dialog.queryByRole("button", { name: "Install and hand off" }),
    ).not.toBeInTheDocument();
    await userEvent.click(dialog.getByRole("button", { name: "Close" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  },
};

export const ListCards: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole("button", { name: "Cards" }));
    await expect(canvas.getByRole("button", { name: "Cards" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await expect(
      canvas.getByRole("button", { name: "Compact rows" }),
    ).toHaveAttribute("aria-pressed", "false");
    const list = within(canvas.getByRole("list"));
    for (const number of [432, 431, 428, 425, 422, 419, 402]) {
      const link = await list.findByRole("link", {
        name: new RegExp(`#${number}`),
      });
      await expect(link).toBeVisible();
    }
    const { card: card428 } = await cardFor(canvasElement, 428);
    await waitFor(() => expect(card428.getByText("Ready")).toBeVisible());
    await expect(
      card428.getByRole("button", { name: "Install" }),
    ).toBeEnabled();
    const { card: card431 } = await cardFor(canvasElement, 431);
    await waitFor(() => expect(card431.getByText("Building")).toBeVisible());
    await expect(
      card431.getByRole("button", { name: "Install" }),
    ).toBeDisabled();
    await expect(card431.getByText("Draft")).toBeVisible();
    const description = card428.getByText(/Wi-Fi dropped after Soft suspend/);
    await expect(description).toHaveClass("line-clamp-3");
    await userEvent.click(card428.getByRole("button", { name: "More" }));
    await expect(card428.getByRole("button", { name: "Less" })).toBeVisible();
    await expect(description).not.toHaveClass("line-clamp-3");
  },
};

export const StableUpToDate: Story = {
  args: {
    api: spyApi({
      getOverview: async () => ({
        ...signedOutOverview,
        stable: { tag: "v0.13.0", comparison: "equal" },
      }),
    }),
  },
  tags: ["visual"],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("v0.13.0");
    await expect(canvas.getByText("Up to date")).toBeVisible();
    await expect(
      canvas.getByText("You already have this version."),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Install" }),
    ).toBeDisabled();
    await expect(
      canvas.getByText(
        "Installing Main branch and pull request Builds needs a one-time GitHub sign-in. The Stable release does not.",
      ),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Sign in to GitHub" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("heading", { name: "Main branch" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("heading", { name: "Pull requests" }),
    ).not.toBeInTheDocument();
    await settle();
  },
};

export const FindMissing: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: /#428/ });
    const input = canvas.getByLabelText("Pull request number, for example 412");
    const find = canvas.getByRole("button", { name: "Find" });
    await expect(find).toBeDisabled();
    await userEvent.type(input, "999");
    await expect(input).toHaveValue("999");
    await expect(find).toBeEnabled();
    await userEvent.click(find);
    await canvas.findByText("No pull request exists with that number.");
    await expect(args.api.getPullRequest).toHaveBeenCalledOnce();
    await expect(args.api.getPullRequest).toHaveBeenCalledWith("123456", 999);
    await userEvent.clear(input);
    await expect(input).toHaveValue("");
    await expect(find).toBeDisabled();
    await userEvent.type(input, "a12b3");
    await expect(input).toHaveValue("123");
    await expect(find).toBeEnabled();
  },
};

const loadMoreGate = Promise.withResolvers<void>();
const loadMoreApi = spyApi({
  listPullRequests: async (_token, page) => {
    if (page === 1) {
      return {
        pullRequests: pulls.map((pr) => ({ ...pr, status: unresolved })),
        hasMore: true,
      };
    }
    await loadMoreGate.promise;
    return {
      pullRequests: morePulls.map((pr) => ({
        ...pr,
        status: unresolved,
      })),
      hasMore: false,
    };
  },
});

export const LoadMore: Story = {
  args: { api: loadMoreApi },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: /#428/ });
    await expect(canvas.getAllByRole("button", { name: /^#\d+/ })).toHaveLength(
      7,
    );
    const loadMore = canvas.getByRole("button", { name: "Load 10 more" });
    await expect(loadMore).toBeEnabled();
    await userEvent.click(loadMore);
    await waitFor(() => expect(loadMore).toBeDisabled());
    loadMoreGate.resolve();
    await canvas.findByText(/Older pull request 390/);
    await waitFor(() =>
      expect(canvas.getAllByRole("button", { name: /^#\d+/ })).toHaveLength(19),
    );
    await expect(
      canvas.queryByRole("button", { name: "Load 10 more" }),
    ).not.toBeInTheDocument();
    await expect(canvas.getByText("No more open pull requests.")).toBeVisible();
    await expect(args.api.listPullRequests).toHaveBeenCalledWith("123456", 1);
    await expect(args.api.listPullRequests).toHaveBeenCalledWith("123456", 2);
  },
};

export const ConfirmPullRequest: Story = {
  play: async ({ canvasElement }) => {
    await openCompactPr(canvasElement, 428);
    const dialog = await inDialog();
    await waitFor(() =>
      expect(dialog.getByText("Install PR #428 Build?")).toBeVisible(),
    );
    await expect(
      dialog.getByText("fix(suspend): keep Wi-Fi lease across Soft suspend"),
    ).toBeVisible();
    await expect(dialog.getByText(/@OGKevin/)).toBeVisible();
    await expect(dialog.getByText("e4f5a6b")).toBeVisible();
    await expect(dialog.getByText("Ready")).toBeVisible();
    await expect(
      dialog.getByText(
        "Wi-Fi dropped after Soft suspend while an import was running. The lease now survives the nap.",
      ),
    ).toBeVisible();
    await expect(dialog.getByRole("link", { name: "GitHub" })).toHaveAttribute(
      "href",
      "https://github.com/OGKevin/cadmus/pull/428",
    );
    await expect(
      dialog.getByRole("button", { name: "Install and hand off" }),
    ).toBeEnabled();
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    await openCompactPr(canvasElement, 428);
    const reopened = await inDialog();
    await waitFor(() =>
      expect(
        reopened.getByRole("button", { name: "Install and hand off" }),
      ).toBeEnabled(),
    );
  },
};

export const ConfirmForkPullRequest: Story = {
  play: async ({ canvasElement }) => {
    await openCompactPr(canvasElement, 425);
    const dialog = await inDialog();
    await waitFor(() =>
      expect(dialog.getByText("Install PR #425 Build?")).toBeVisible(),
    );
    await expect(
      dialog.getByText(
        "This Build comes from @reader-nl's fork. It runs code that is not part of Cadmus yet. Install it only if you trust the author.",
      ),
    ).toBeVisible();
    await expect(dialog.getByText("Fork")).toBeVisible();
    await expect(dialog.getByText("Ready")).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Install and hand off" }),
    ).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  },
};

export const ConfirmMainBranch: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const installButton = await canvas.findByRole("button", {
      name: "Install bead123",
    });
    const main = sectionFor(canvasElement, "Main branch");
    await expect(main.getByText("Building")).toBeVisible();
    const progress = main.getByRole("progressbar");
    await expect(progress).toHaveAttribute("aria-valuenow", "6");
    await expect(
      main.getByText(/Latest ready Build: bead123, built .* ago\./),
    ).toBeVisible();
    await userEvent.click(installButton);
    const dialog = await inDialog();
    await expect(
      dialog.getByText("Install Main branch Build bead123?"),
    ).toBeVisible();
    await expect(
      dialog.getByText(
        "Companion stops and the device takes over: it downloads the Build, installs it and reboots. Follow the progress and cancel on the device. Needs at least 20% battery.",
      ),
    ).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Install and hand off" }),
    ).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  },
};

export const HandedOff: Story = {
  args: { api: spyApi() },
  tags: ["visual"],
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await openCompactPr(canvasElement, 428);
    await confirmOnDevice();
    await expect(args.api.install).toHaveBeenCalledOnce();
    await expect(args.api.install).toHaveBeenCalledWith("123456", {
      kind: "pullRequest",
      number: 428,
      runId: 12,
      headSha: "e4f5a6b",
    });
    await expect(args.api.getBuildStatus).toHaveBeenCalledWith(
      "123456",
      428,
      "e4f5a6b",
      true,
    );
    await expect(
      canvas.getByRole("heading", { name: "Continue on your device" }),
    ).toBeVisible();
    await expect(
      canvas.getByText(
        "Your device is installing the PR #428 Build. Companion has stopped; follow the progress, or cancel, on the device. It reboots when the update is done.",
      ),
    ).toBeVisible();
    await expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("heading", { name: "Pull requests" }),
    ).not.toBeInTheDocument();
    await settle();
  },
};

export const InstallFailed: Story = {
  args: {
    api: spyApi({
      install: async () => ({
        result: "batteryTooLow",
        requiredBytes: 0,
        availableBytes: 0,
      }),
    }),
  },
  play: async ({ args, canvasElement }) => {
    await openCompactPr(canvasElement, 428);
    await userEvent.click(
      await screen.findByRole("button", { name: "Install and hand off" }),
    );
    await screen.findByText(
      "The battery is too low. Cadmus needs at least 20%; charge the device and try again.",
    );
    const dialog = await inDialog();
    await expect(dialog.getByText("Install PR #428 Build?")).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Install and hand off" }),
    ).toBeEnabled();
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeEnabled();
    await expect(
      screen.queryByText("Continue on your device"),
    ).not.toBeInTheDocument();
    await expect(args.api.install).toHaveBeenCalledOnce();
    await expect(args.api.install).toHaveBeenCalledWith("123456", {
      kind: "pullRequest",
      number: 428,
      runId: 12,
      headSha: "e4f5a6b",
    });
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  },
};

export const InstallInsufficientSpace: Story = {
  args: {
    api: spyApi({
      install: async () => ({
        result: "insufficientSpace",
        requiredBytes: 64 * 1024 * 1024,
        availableBytes: 5 * 1024 * 1024,
      }),
    }),
  },
  play: async ({ args, canvasElement }) => {
    await openCompactPr(canvasElement, 428);
    await userEvent.click(
      await screen.findByRole("button", { name: "Install and hand off" }),
    );
    await screen.findByText(
      "There is not enough space: 64 MB needed, 5.0 MB free.",
    );
    const dialog = await inDialog();
    await expect(
      dialog.getByRole("button", { name: "Install and hand off" }),
    ).toBeEnabled();
    await expect(
      screen.queryByText("Continue on your device"),
    ).not.toBeInTheDocument();
    await expect(args.api.install).toHaveBeenCalledOnce();
    await expect(args.api.install).toHaveBeenCalledWith("123456", {
      kind: "pullRequest",
      number: 428,
      runId: 12,
      headSha: "e4f5a6b",
    });
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  },
};

export const ConfirmForkFromCards: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole("button", { name: "Cards" }));
    await expect(canvas.getByRole("button", { name: "Cards" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    const { card: card425 } = await cardFor(canvasElement, 425);
    await waitFor(() => expect(card425.getByText("Ready")).toBeVisible());
    await expect(card425.getByText("Fork")).toBeVisible();
    await expect(
      card425.getByText(/Adds nl hyphenation patterns/),
    ).toBeVisible();
    await userEvent.click(card425.getByRole("button", { name: "More" }));
    await expect(card425.getByRole("button", { name: "Less" })).toBeVisible();
    await openCardPr(canvasElement, 425);
    const dialog = await inDialog();
    await waitFor(() =>
      expect(dialog.getByText("Install PR #425 Build?")).toBeVisible(),
    );
    await expect(
      dialog.getByText(
        "This Build comes from @reader-nl's fork. It runs code that is not part of Cadmus yet. Install it only if you trust the author.",
      ),
    ).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Install and hand off" }),
    ).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  },
};

export const ListEmpty: Story = {
  args: {
    api: spyApi({
      listPullRequests: async () => ({
        pullRequests: [],
        hasMore: false,
      }),
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("No open pull requests.");
    await expect(
      canvas.getByRole("heading", { name: "Pull requests" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("heading", { name: "Stable release" }),
    ).toBeVisible();
    await expect(
      canvas.queryAllByRole("button", { name: /^#\d+/ }),
    ).toHaveLength(0);
    await expect(
      canvas.queryByRole("button", { name: "Load 10 more" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByText("No more open pull requests."),
    ).not.toBeInTheDocument();
    await expect(
      canvas.getByLabelText("Pull request number, for example 412"),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Compact rows" }),
    ).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Cards" })).toBeVisible();
    await expect(args.api.getOverview).toHaveBeenCalledOnce();
    await expect(args.api.listPullRequests).toHaveBeenCalledOnce();
    await expect(args.api.listPullRequests).toHaveBeenCalledWith("123456", 1);
  },
};

export const LoadError: Story = {
  args: {
    api: spyApi({
      getOverview: async () => {
        throw new Error(
          "Companion request failed: unavailable: connection refused",
        );
      },
    }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not load OTA updates.");
    await expect(
      canvas.getByText(
        "Companion request failed: unavailable: connection refused",
      ),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("heading", { name: "Stable release" }),
    ).not.toBeInTheDocument();
    const retry = canvas.getByRole("button", { name: "Try again" });
    await expect(retry).toBeEnabled();
    await userEvent.click(retry);
    await waitFor(() => expect(args.api.getOverview).toHaveBeenCalledTimes(2));
    await expect(canvas.getByText("Could not load OTA updates.")).toBeVisible();
  },
};

export const StableUnavailable: Story = {
  args: {
    api: spyApi({
      getOverview: async () => ({
        ...signedOutOverview,
        stable: null,
      }),
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not look up the Stable release.");
    await expect(
      canvas.getByRole("heading", { name: "Stable release" }),
    ).toBeVisible();
    await expect(canvas.queryByText("v0.13.0")).not.toBeInTheDocument();
    await expect(
      canvas.queryByText("Update available"),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Install" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.getByText(
        "Installing Main branch and pull request Builds needs a one-time GitHub sign-in. The Stable release does not.",
      ),
    ).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Sign in to GitHub" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("heading", { name: "Main branch" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("heading", { name: "Pull requests" }),
    ).not.toBeInTheDocument();
  },
};

export const PhoneSignedOut: Story = {
  args: { ...phone, api: signedOutApi() },
  tags: ["visual"],
  play: SignedOut.play,
};

export const PhoneSigningIn: Story = {
  args: { ...phone, api: signingInApi() },
  play: SigningIn.play,
};

export const PhoneList: Story = {
  args: { ...phone, api: spyApi() },
  play: List.play,
};

export const PhoneListCards: Story = {
  args: phone,
  play: ListCards.play,
};

export const PhoneConfirmFork: Story = {
  args: phone,
  play: ConfirmForkPullRequest.play,
};

export const PhoneHandedOff: Story = {
  args: { ...phone, api: spyApi() },
  tags: ["visual"],
  play: HandedOff.play,
};
