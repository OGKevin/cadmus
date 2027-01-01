import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";
import type { DictionariesOverview } from "@/lib/companion";
import { inDialog } from "@/lib/story-test";
import type { CompanionDictionariesApi } from "./index";
import type { CompanionUploadApi } from "./upload";
import {
  type Args,
  ago,
  AVAILABLE_TAB,
  overviewWith,
  downloading,
  failed,
  spyApi,
  fixedOverviewApi,
  pageMeta,
} from "./story-fixtures";

const meta: Meta<Args> = {
  ...pageMeta,
  title: "Companion/Dictionaries/Page",
};

export default meta;
type Story = StoryObj<Args>;

function pollRecoversFixture() {
  let calls = 0;
  const overview = overviewWith(undefined, [downloading]);
  const api = spyApi({
    getOverview: async () => {
      calls += 1;
      if (calls === 2) throw new Error("device is busy");
      return overview;
    },
    refresh: async () => overview,
  });
  return {
    api,
    reset: () => {
      calls = 0;
      api.getOverview.mockClear();
      api.refresh.mockClear();
    },
  };
}

const pollRecovers = pollRecoversFixture();

export const Loading: Story = {
  args: {
    api: spyApi({
      getOverview: () => new Promise<DictionariesOverview>(() => undefined),
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      await canvas.findByLabelText("Loading dictionaries."),
    ).toBeVisible();
    await expect(canvas.queryByRole("tab")).not.toBeInTheDocument();
  },
};

export const LoadError: Story = {
  args: {
    api: spyApi({
      getOverview: async () => {
        throw Object.assign(new Error("device is busy"), {
          code: "unavailable",
        });
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not load dictionaries.");
    await expect(canvas.getByText("device is busy")).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Try again" }),
    ).toBeVisible();
  },
};

export const Loaded: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Installed 4" });
    await expect(
      canvas.getByRole("tab", { name: AVAILABLE_TAB }),
    ).toBeInTheDocument();
    await expect(canvas.getByText("Installed dictionaries")).toBeVisible();
    await expect(
      canvas.getAllByText("With etymologies").length,
    ).toBeGreaterThan(0);
    await expect(canvas.getByText("Added manually")).toBeVisible();
    await expect(
      canvas.getByRole("button", { name: "Update all (2)" }),
    ).toBeVisible();
    await expect(args.api.getOverview).toHaveBeenCalledOnce();
    await expect(args.api.listAvailable).toHaveBeenCalledTimes(2);
    await expect(args.api.refresh).toHaveBeenCalledWith("123456", true);
  },
};

export const CompactCards: Story = {
  args: { frame: "phone" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Installed 4" });
    await waitFor(() =>
      expect(canvas.queryByRole("table")).not.toBeInTheDocument(),
    );
    await expect(
      canvas.getByRole("button", { name: "French · français" }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("tab", { name: AVAILABLE_TAB }));
    await waitFor(() =>
      expect(canvas.queryByRole("table")).not.toBeInTheDocument(),
    );
  },
};

export const Refresh: Story = {
  args: { initialTab: "available", api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const refresh = canvas.getByRole("button", { name: "Refresh" });
    await waitFor(() => expect(refresh).toBeEnabled());
    await userEvent.click(refresh);
    await waitFor(() =>
      expect(args.api.refresh).toHaveBeenCalledWith("123456", false),
    );
    await expect(args.api.refresh).toHaveBeenCalledTimes(2);
    await expect(args.api.listAvailable).toHaveBeenCalledTimes(3);
  },
};

export const RefreshSchedule: Story = {
  args: { initialTab: "available", api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const refresh = canvas.getByRole("button", { name: "Refresh" });
    await waitFor(() =>
      expect(args.api.refresh).toHaveBeenCalledWith("123456", true),
    );
    await waitFor(() => expect(refresh).toBeEnabled());
    await userEvent.click(refresh);
    await waitFor(() =>
      expect(args.api.refresh).toHaveBeenCalledWith("123456", false),
    );
  },
};

export const RefreshPending: Story = {
  args: { initialTab: "available", api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const refresh = canvas.getByRole("button", { name: "Refresh" });
    await waitFor(() => expect(refresh).toBeEnabled());
    const { promise, resolve } = Promise.withResolvers<DictionariesOverview>();
    const refreshMock = args.api
      .refresh as CompanionDictionariesApi["refresh"] & {
      mockImplementationOnce: (
        implementation: CompanionDictionariesApi["refresh"],
      ) => void;
    };
    refreshMock.mockImplementationOnce(() => promise);
    await userEvent.click(refresh);
    await expect(refresh).toBeDisabled();
    await expect(
      await canvas.findByRole("status", { name: "Checking for updates…" }),
    ).toBeVisible();
    await userEvent.click(canvas.getByRole("tab", { name: "Installed 4" }));
    await expect(
      await canvas.findByRole("status", { name: "Checking for updates…" }),
    ).toBeVisible();
    resolve(overviewWith());
    await waitFor(() =>
      expect(canvas.queryByRole("status")).not.toBeInTheDocument(),
    );
  },
};

export const FirstCatalogueLoading: Story = {
  args: {
    initialTab: "available",
    api: spyApi({
      listAvailable: async () => [],
      refresh: () => new Promise<DictionariesOverview>(() => undefined),
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Available 0" });
    await expect(
      await canvas.findByRole("status", { name: "Checking for updates…" }),
    ).toBeVisible();
    await expect(
      canvas.queryByText("No dictionaries match your filters"),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByText("The list is not loaded yet"),
    ).not.toBeInTheDocument();
  },
};

export const FirstCatalogueFailed: Story = {
  args: {
    initialTab: "available",
    api: spyApi({
      listAvailable: async () => [],
      refresh: async () => {
        throw new Error("source check failed");
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("source check failed");
    await expect(
      await canvas.findByText("The list is not loaded yet"),
    ).toBeVisible();
    await expect(
      canvas.queryByText("No dictionaries match your filters"),
    ).not.toBeInTheDocument();
  },
};

export const RefreshError: Story = {
  args: {
    api: spyApi({
      refresh: async () => {
        throw new Error("source check failed");
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not check the Dictionary sources.");
    await expect(canvas.getByText("source check failed")).toBeVisible();
  },
};

function refreshAfterUploadFailsFixture() {
  let overviewCalls = 0;
  const api = spyApi({
    getOverview: async () => {
      overviewCalls += 1;
      if (overviewCalls === 2) throw new Error("device is busy");
      return overviewWith();
    },
  });
  return {
    api,
    reset: () => {
      overviewCalls = 0;
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.listAvailable.mockClear();
    },
  };
}

const refreshAfterUploadFails = refreshAfterUploadFailsFixture();

function uploadApiWith(): CompanionUploadApi {
  return {
    start: async () => ({ refusal: null, upload: "u1", maxPartBytes: 4 }),
    sendPart: async () => undefined,
    finish: async () => ({ refusal: null, dictionary: "manual-spanish" }),
    cancel: async () => undefined,
  };
}

export const RefreshAfterUploadFails: Story = {
  args: {
    api: refreshAfterUploadFails.api,
    uploadApi: uploadApiWith(),
  },
  beforeEach: refreshAfterUploadFails.reset,
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const open = await canvas.findByRole("button", {
      name: "Add your own dictionary",
    });
    await userEvent.click(open);
    const dialog = await inDialog();
    const input = dialog.getByLabelText(
      "Choose dictionary files",
    ) as HTMLInputElement;
    await userEvent.upload(input, new File([new Uint8Array(8)], "spanish.zip"));
    await userEvent.click(dialog.getByRole("button", { name: "Upload" }));
    await dialog.findByText("Dictionary added");
    await waitFor(() => expect(args.api.getOverview).toHaveBeenCalledTimes(2));
    await userEvent.click(dialog.getByRole("button", { name: "Done" }));
    await canvas.findByText("Could not check the Dictionary sources.");
    await expect(canvas.getByText("device is busy")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await waitFor(() =>
      expect(args.api.refresh).toHaveBeenCalledWith("123456", false),
    );
    await waitFor(() =>
      expect(
        canvas.queryByText("Could not check the Dictionary sources."),
      ).not.toBeInTheDocument(),
    );
  },
};

export const PollRecovers: Story = {
  args: { api: pollRecovers.api },
  beforeEach: pollRecovers.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not load dictionaries.", undefined, {
      timeout: 4000,
    });
    await expect(canvas.getByText("device is busy")).toBeVisible();
    await waitFor(
      () =>
        expect(
          canvas.queryByText("Could not load dictionaries."),
        ).not.toBeInTheDocument(),
      { timeout: 4000 },
    );
  },
};

const sourceFailedOverview = () =>
  overviewWith(
    undefined,
    [],
    [{ source: "readerDictMonolingual", checked: ago(60), failed: true }],
  );

const sourceFailedApi = fixedOverviewApi(sourceFailedOverview());

export const SourceFailed: Story = {
  args: { api: sourceFailedApi },
  beforeEach: () => {
    sourceFailedApi.refresh.mockClear();
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("reader.dict monolingual could not be checked");
    await expect(
      canvas.getByText(/Showing the list checked .* ago/),
    ).toBeVisible();
    const retry = canvas.getByRole("button", { name: "Try again" });
    await waitFor(() => expect(args.api.refresh).toHaveBeenCalledOnce());
    await expect(retry).toBeEnabled();
    await userEvent.click(retry);
    await waitFor(() => expect(args.api.refresh).toHaveBeenCalledTimes(2));
  },
};

export const TwoSourcesFailed: Story = {
  args: {
    api: fixedOverviewApi(
      overviewWith(
        undefined,
        [],
        [
          { source: "readerDictMonolingual", checked: ago(60), failed: true },
          { source: "readerDictPaid", checked: ago(60), failed: true },
        ],
      ),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("reader.dict monolingual could not be checked");
    await expect(
      canvas.getByText("reader.dict paid could not be checked"),
    ).toBeVisible();
    await expect(
      canvas.getAllByText(/Showing the list checked .* ago/),
    ).toHaveLength(2);
  },
};

export const SourceNeverChecked: Story = {
  args: {
    api: fixedOverviewApi(
      overviewWith(
        undefined,
        [],
        [{ source: "readerDictMonolingual", checked: "", failed: true }],
      ),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("reader.dict monolingual could not be checked");
    await expect(
      canvas.getByText(
        "Its list has not been loaded yet. Other Dictionary sources are still available.",
      ),
    ).toBeVisible();
  },
};

const phoneSourceFailedApi = fixedOverviewApi(sourceFailedOverview());

export const PhoneSourceFailed: Story = {
  ...SourceFailed,
  args: {
    ...SourceFailed.args,
    frame: "phone",
    api: phoneSourceFailedApi,
  },
  beforeEach: () => {
    phoneSourceFailedApi.refresh.mockClear();
  },
};

export const PhoneSourceNeverChecked: Story = {
  ...SourceNeverChecked,
  args: { ...SourceNeverChecked.args, frame: "phone" },
};
