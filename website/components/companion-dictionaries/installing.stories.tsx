import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, screen, userEvent, waitFor, within } from "storybook/test";
import type { DictionariesOverview, InstallOption } from "@/lib/companion";
import { inDialog } from "@/lib/story-test";
import {
  type Args,
  AVAILABLE_TAB,
  downloading,
  queued,
  failed,
  mb,
  spyApi,
  overviewApi,
  overviewWith,
  pageMeta,
  pendingEsFr,
  progress,
  installedRow,
  purchasesApiWith,
  storyWithControls,
} from "./story-fixtures";

const meta: Meta<Args> = {
  ...pageMeta,
  title: "Companion/Dictionaries/Installing",
};

export default meta;
type Story = StoryObj<Args>;

function stalePollFixture() {
  let calls = 0;
  let installed = false;
  let resolveHeld: ((overview: DictionariesOverview) => void) | null = null;
  let held: Promise<DictionariesOverview> | null = null;
  const current = () =>
    overviewWith(undefined, installed ? [downloading, queued] : [downloading]);
  const api = spyApi({
    getOverview: () => {
      calls += 1;
      if (calls === 2) {
        const deferred = Promise.withResolvers<DictionariesOverview>();
        held = deferred.promise;
        resolveHeld = deferred.resolve;
        return held;
      }
      return Promise.resolve(current());
    },
    refresh: async () => current(),
    install: async (_token, id, etymologies) => {
      installed = true;
      return overviewWith(undefined, [
        downloading,
        { ...queued, id, etymologies },
      ]);
    },
  });
  return {
    api,
    calls: () => calls,
    pending: () => ({ resolve: resolveHeld, promise: held }),
    reset: () => {
      calls = 0;
      installed = false;
      resolveHeld = null;
      held = null;
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.install.mockClear();
    },
  };
}

const stalePoll = stalePollFixture();

function etymologyLateFixture() {
  const pending = new Map<
    string,
    {
      resolve: (options: InstallOption[]) => void;
      promise: Promise<InstallOption[]>;
    }
  >();
  const api = spyApi({
    getInstallOptions: (_token, id) => {
      const deferred = Promise.withResolvers<InstallOption[]>();
      pending.set(id, {
        resolve: deferred.resolve,
        promise: deferred.promise,
      });
      return deferred.promise;
    },
  });
  return {
    api,
    pending,
    reset: () => {
      pending.clear();
      api.getInstallOptions.mockClear();
    },
  };
}

const etymologyLate = etymologyLateFixture();

function lateReloadFixture() {
  let calls = 0;
  let installed = false;
  let held = Promise.withResolvers<DictionariesOverview>();
  const current = () => overviewWith(undefined, installed ? [queued] : []);
  const api = spyApi({
    getOverview: () => {
      calls += 1;
      return calls === 2 ? held.promise : Promise.resolve(current());
    },
    refresh: async () => current(),
    install: async () => {
      installed = true;
      return current();
    },
  });
  return {
    api,
    calls: () => calls,
    /** Answers the waiting reload with what Cadmus had before the install. */
    answerReload: async () => {
      held.resolve(overviewWith());
      await held.promise;
    },
    reset: () => {
      calls = 0;
      installed = false;
      held = Promise.withResolvers<DictionariesOverview>();
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.install.mockClear();
    },
  };
}

const lateReload = lateReloadFixture();

export const Install: Story = {
  args: { initialTab: "available", api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const row = canvas
      .getByRole("button", { name: "Dutch · Nederlands" })
      .closest("tr");
    if (!row) throw new Error("Dutch entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Install" }));
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-nl",
      false,
    );
    await expect(progress(canvasElement).getByText("Queued")).toBeVisible();
  },
};

export const EtymologyChoice: Story = {
  args: { initialTab: "available", initialSearch: "espanol" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const row = canvas
      .getByRole("button", { name: "Spanish · español" })
      .closest("tr");
    if (!row) throw new Error("Spanish entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Install" }));
    const dialog = await inDialog();
    await dialog.findByRole("heading", { name: "Include etymologies?" });
    await dialog.findByText("30 MB download · default");
    await dialog.findByText("38 MB download");
    await expect(
      dialog.getByRole("radio", { name: /Without etymologies/ }),
    ).toBeChecked();
  },
};

export const EtymologyLateAnswer: Story = {
  args: { initialTab: "available", api: etymologyLate.api },
  beforeEach: etymologyLate.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const arabicRow = canvas
      .getByRole("button", { name: /^Arabic/ })
      .closest("tr");
    if (!arabicRow) throw new Error("Arabic entry is not in a row");
    await userEvent.click(
      within(arabicRow).getByRole("button", { name: "Install" }),
    );
    const first = await inDialog();
    await first.findByRole("heading", { name: "Include etymologies?" });
    await userEvent.click(first.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    const armenianRow = canvas
      .getByRole("button", { name: /^Armenian/ })
      .closest("tr");
    if (!armenianRow) throw new Error("Armenian entry is not in a row");
    await userEvent.click(
      within(armenianRow).getByRole("button", { name: "Install" }),
    );
    const dialog = await inDialog();
    const second = etymologyLate.pending.get("reader-hy");
    const stale = etymologyLate.pending.get("reader-ar");
    if (!second || !stale)
      throw new Error("install options were not requested");
    second.resolve([
      { etymologies: false, downloadBytes: mb(11) },
      { etymologies: true, downloadBytes: mb(12) },
    ]);
    await second.promise;
    await dialog.findByText("11 MB download · default");
    stale.resolve([
      { etymologies: false, downloadBytes: mb(31.6) },
      { etymologies: true, downloadBytes: mb(40.1) },
    ]);
    await stale.promise;
    await new Promise(requestAnimationFrame);
    await expect(dialog.getByText("11 MB download · default")).toBeVisible();
    await expect(
      dialog.queryByText("32 MB download · default"),
    ).not.toBeInTheDocument();
  },
};

export const InstallWithEtymologies: Story = {
  args: { initialTab: "available", initialSearch: "espanol", api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const row = canvas
      .getByRole("button", { name: "Spanish · español" })
      .closest("tr");
    if (!row) throw new Error("Spanish entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Install" }));
    const dialog = await inDialog();
    await userEvent.click(
      dialog.getByRole("radio", { name: /With etymologies/ }),
    );
    await userEvent.click(dialog.getByRole("button", { name: "Install" }));
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-es",
      true,
    );
  },
};

export const EtymologySizesUnavailable: Story = {
  args: {
    initialTab: "available",
    initialSearch: "espanol",
    api: spyApi({
      getInstallOptions: async () => {
        throw new Error("sizes unavailable");
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const row = canvas
      .getByRole("button", { name: "Spanish · español" })
      .closest("tr");
    if (!row) throw new Error("Spanish entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Install" }));
    const dialog = await inDialog();
    await dialog.findByText("Download sizes are unavailable.");
  },
};

export const EtymologyCanceled: Story = {
  args: { initialTab: "available", initialSearch: "espanol", api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const row = canvas
      .getByRole("button", { name: "Spanish · español" })
      .closest("tr");
    if (!row) throw new Error("Spanish entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Install" }));
    const dialog = await inDialog();
    await dialog.findByRole("heading", { name: "Include etymologies?" });
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    const refresh = canvas.getByRole("button", { name: "Refresh" });
    await waitFor(() => expect(refresh).toBeEnabled());
    await userEvent.click(refresh);
    await expect(args.api.refresh).toHaveBeenCalledTimes(2);
  },
};

export const TwoInstalls: Story = {
  args: { api: overviewApi(downloading, queued) },
  play: async ({ canvasElement }) => {
    const section = progress(canvasElement);
    await section.findByText("Queued");
    await expect(section.getByRole("meter")).toBeInTheDocument();
    await expect(section.getByText("1.8 MB of 3.8 MB")).toBeVisible();
    await expect(section.getByText("Downloading")).toBeVisible();
    await expect(
      section.getAllByRole("button", { name: "Cancel" }),
    ).toHaveLength(2);
    await expect(
      section.getByText("Installs stop when you close Companion in Cadmus."),
    ).toBeVisible();
  },
};

export const StalePoll: Story = {
  args: { api: stalePoll.api },
  beforeEach: stalePoll.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Installed 4" });
    await waitFor(() => expect(stalePoll.calls()).toBe(2), { timeout: 4000 });
    await userEvent.click(
      installedRow(canvasElement, "Italian · italiano").getByRole("button", {
        name: "Update",
      }),
    );
    const section = progress(canvasElement);
    await section.findByText("Queued");
    const pending = stalePoll.pending();
    if (!pending.resolve || !pending.promise) {
      throw new Error("poll response was not held");
    }
    pending.resolve(overviewWith());
    await pending.promise;
    await waitFor(() => expect(stalePoll.calls()).toBeGreaterThanOrEqual(3), {
      timeout: 4000,
    });
    await expect(section.getByText("Queued")).toBeVisible();
  },
};

export const LateReload: Story = {
  args: {
    api: lateReload.api,
    purchasesApi: purchasesApiWith({}, { pending: [pendingEsFr] }),
  },
  beforeEach: lateReload.reset,
  render: storyWithControls((api) => [
    {
      label: "(story) simulate payment",
      run: () => api.markPaid(pendingEsFr.id),
    },
  ]),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Installed 4" });
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate payment",
        hidden: true,
      }),
    );
    await waitFor(() => expect(lateReload.calls()).toBe(2));
    await userEvent.click(
      installedRow(canvasElement, "Italian · italiano").getByRole("button", {
        name: "Update",
      }),
    );
    await canvas.findByText("Queued");
    await lateReload.answerReload();
    await new Promise(requestAnimationFrame);
    await expect(canvas.getByText("Queued")).toBeVisible();
  },
};

export const PhoneTwoInstalls: Story = {
  ...TwoInstalls,
  args: { ...TwoInstalls.args, frame: "phone" },
};

export const CancelInstall: Story = {
  args: { api: overviewApi(downloading, queued) },
  play: async ({ args, canvasElement }) => {
    const section = progress(canvasElement);
    const row = await section.findByText("French · français");
    const item = row.closest("li");
    if (!item) throw new Error("install row not found");
    await userEvent.click(within(item).getByRole("button", { name: "Cancel" }));
    await expect(args.api.cancel).toHaveBeenCalledWith("123456", "reader-fr");
  },
};

export const InstallFailed: Story = {
  args: { api: overviewApi(failed) },
  play: async ({ canvasElement }) => {
    const section = progress(canvasElement);
    await section.findByText(/There is not enough space for this dictionary/);
    await expect(section.getByRole("button", { name: "Retry" })).toBeVisible();
    await expect(
      section.getByRole("button", { name: "Dismiss" }),
    ).toBeVisible();
    await expect(section.queryByRole("button", { name: "Cancel" })).toBeNull();
  },
};

export const PhoneInstallFailed: Story = {
  ...InstallFailed,
  args: { ...InstallFailed.args, frame: "phone" },
};

export const RetryInstall: Story = {
  args: { api: overviewApi(failed) },
  play: async ({ args, canvasElement }) => {
    const section = progress(canvasElement);
    await userEvent.click(
      await section.findByRole("button", { name: "Retry" }),
    );
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-fr",
      false,
    );
  },
};

export const DismissFailed: Story = {
  args: { api: overviewApi({ ...failed, failure: "damaged" }) },
  play: async ({ args, canvasElement }) => {
    const section = progress(canvasElement);
    await section.findByText(
      /The download is damaged and could not be unpacked/,
    );
    await userEvent.click(section.getByRole("button", { name: "Dismiss" }));
    await expect(args.api.cancel).toHaveBeenCalledWith("123456", "reader-fr");
  },
};
