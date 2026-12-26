import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { inDialog } from "@/lib/story-test";
import {
  type Args,
  AVAILABLE_TAB,
  frenchInstalled,
  improvedInstalled,
  healthySources,
  overviewWith,
  spyApi,
  fixedOverviewApi,
  pageMeta,
  progress,
  installedRow,
  openInstalledDialog,
} from "./story-fixtures";

const meta: Meta<Args> = {
  ...pageMeta,
  title: "Companion/Dictionaries/Installed",
};

export default meta;
type Story = StoryObj<Args>;

function updateAllPartlyFailsFixture() {
  let calls = 0;
  let current = overviewWith();
  const api = spyApi({
    getOverview: async () => current,
    refresh: async () => current,
    install: async (_token, id, etymologies) => {
      calls += 1;
      if (calls === 2) throw new Error("install failed");
      current = overviewWith(undefined, [
        {
          id,
          phase: "queued",
          etymologies,
          downloadedBytes: 0,
          totalBytes: 0,
          failure: "unspecified",
        },
      ]);
      return current;
    },
  });
  return {
    api,
    reset: () => {
      calls = 0;
      current = overviewWith();
      api.getOverview.mockClear();
      api.refresh.mockClear();
      api.install.mockClear();
    },
  };
}

const updateAllPartlyFails = updateAllPartlyFailsFixture();

export const EmptyInstalled: Story = {
  args: { api: fixedOverviewApi(overviewWith([], [], healthySources)) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("No dictionaries installed");
    await userEvent.click(
      canvas.getByRole("button", { name: "Browse available dictionaries" }),
    );
    await expect(
      canvas.getByRole("tab", { name: AVAILABLE_TAB }),
    ).toHaveAttribute("aria-selected", "true");
  },
};

export const UpdateOne: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: "Update all (2)" });
    await userEvent.click(
      installedRow(canvasElement, "French · français").getByRole("button", {
        name: "Update",
      }),
    );
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-fr",
      false,
    );
    await expect(progress(canvasElement).getByText("Queued")).toBeVisible();
  },
};

export const UpdateAll: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Update all (2)" }),
    );
    await waitFor(() => expect(args.api.install).toHaveBeenCalledTimes(2));
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-fr",
      false,
    );
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-it",
      true,
    );
  },
};

export const UpdateAllPartlyFails: Story = {
  args: { api: updateAllPartlyFails.api },
  beforeEach: updateAllPartlyFails.reset,
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Update all (2)" }),
    );
    await waitFor(() => expect(args.api.install).toHaveBeenCalledTimes(2));
    await canvas.findByText("Cadmus could not do that.");
    await expect(canvas.getByText("install failed")).toBeVisible();
    await expect(progress(canvasElement).getByText("Queued")).toBeVisible();
  },
};

export const ImprovedFile: Story = {
  args: {
    api: fixedOverviewApi(
      overviewWith([improvedInstalled], [], healthySources),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Improved file available");
    await expect(
      canvas.queryByText(/→ 2025.01 available/),
    ).not.toBeInTheDocument();
    const row = canvas
      .getByRole("button", { name: "Spanish → French" })
      .closest("tr");
    if (!row) throw new Error("improved dictionary is not in a row");
    await expect(
      within(row).getByRole("button", { name: "Update" }),
    ).toBeVisible();
  },
};

export const NewerFileOnly: Story = {
  args: {
    api: fixedOverviewApi(
      overviewWith(
        [
          {
            ...improvedInstalled,
            availableFileDate: "2026-12-09T00:00:00Z",
          },
        ],
        [],
        healthySources,
      ),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("button", { name: "Spanish → French" });
    const row = installedRow(canvasElement, "Spanish → French");
    await expect(row.getByText("2025.01")).toBeVisible();
    await expect(
      row.getByText("Improved file from Dec 9, 2026 available"),
    ).toBeVisible();
    await openInstalledDialog(canvasElement, "Spanish → French", "Details");
    const dialog = await inDialog();
    await expect(dialog.getByText("2025.01")).toBeVisible();
    await expect(dialog.getByText("Nov 2, 2026 → Dec 9, 2026")).toBeVisible();
  },
};

export const Indexing: Story = {
  args: {
    api: fixedOverviewApi(
      overviewWith([
        {
          ...frenchInstalled,
          version: "2025.01",
          availableVersion: "",
          indexing: { indexed: 6200, total: 12_400 },
        },
      ]),
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Indexing 6,200 of 12,400");
    await expect(canvas.getByRole("progressbar")).toHaveAttribute(
      "aria-valuenow",
      "6200",
    );
  },
};
