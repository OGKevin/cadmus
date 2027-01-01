import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { inDialog } from "@/lib/story-test";
import {
  type Args,
  LICENCE,
  AVAILABLE_TAB,
  paidInstalled,
  healthySources,
  overviewWith,
  spyApi,
  fixedOverviewApi,
  purchasedEsFr,
  purchasedFrEs,
  purchasesApiWith,
  pageMeta,
  openInstalledDialog,
} from "./story-fixtures";

const meta: Meta<Args> = {
  ...pageMeta,
  title: "Companion/Dictionaries/Details",
};

export default meta;
type Story = StoryObj<Args>;

export const Details: Story = {
  args: { api: spyApi() },
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "French · français", "Details");
    const dialog = await inDialog();
    await dialog.findByText(LICENCE);
    await dialog.findByText("142,000");
    await dialog.findByText("32 MB");
    await dialog.findByRole("button", {
      name: "Download again with etymologies",
    });
  },
};

export const DetailsNotInstalled: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const row = canvas
      .getByRole("button", { name: "Dutch · Nederlands" })
      .closest("tr");
    if (!row) throw new Error("Dutch entry is not in a row");
    await userEvent.click(within(row).getByRole("button", { name: "Details" }));
    const dialog = await inDialog();
    await dialog.findByText(LICENCE);
    await expect(dialog.queryByText("Installed size")).not.toBeInTheDocument();
    await dialog.findByText("Wiktionary data");
    await dialog.findByText("Aug 5, 2024");
    await expect(dialog.queryByText("File updated")).not.toBeInTheDocument();
    await expect(
      dialog.getByRole("link", { name: "View at reader.dict" }),
    ).toHaveAttribute("href", "https://www.reader-dict.com/get/nl/nl");
  },
};

export const DetailsRefunded: Story = {
  args: {
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      { dictionaries: [{ ...purchasedFrEs, status: "revoked" }] },
    ),
  },
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "French → Spanish", "Details");
    const dialog = await inDialog();
    await dialog.findByText(LICENCE);
    await expect(
      dialog.queryByRole("button", { name: /Download again/ }),
    ).not.toBeInTheDocument();
  },
};

export const DetailsNeedsRestoreAvailable: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [{ ...purchasedEsFr, status: "needsRestore" }],
      },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const row = await canvas.findByRole("button", { name: "Spanish → French" });
    const tableRow = row.closest("tr");
    if (!tableRow) throw new Error("Spanish → French entry is not in a row");
    await userEvent.click(
      within(tableRow).getByRole("button", { name: "Details" }),
    );
    const dialog = await inDialog();
    await expect(
      dialog.queryByRole("button", { name: "Buy" }),
    ).not.toBeInTheDocument();
    await expect(
      dialog.queryByRole("button", { name: "Install" }),
    ).not.toBeInTheDocument();
    await expect(
      dialog.queryByRole("button", { name: "Update" }),
    ).not.toBeInTheDocument();
    await expect(
      dialog.queryByRole("button", { name: /Download again/ }),
    ).not.toBeInTheDocument();
  },
};

export const DetailsNeedsRestoreInstalled: Story = {
  args: {
    initialTab: "installed",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [{ ...purchasedFrEs, status: "needsRestore" }],
      },
    ),
  },
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "French → Spanish", "Details");
    const dialog = await inDialog();
    await expect(
      dialog.queryByRole("button", { name: "Buy" }),
    ).not.toBeInTheDocument();
    await expect(
      dialog.queryByRole("button", { name: "Install" }),
    ).not.toBeInTheDocument();
    await expect(
      dialog.queryByRole("button", { name: "Update" }),
    ).not.toBeInTheDocument();
    await expect(
      dialog.queryByRole("button", { name: /Download again/ }),
    ).not.toBeInTheDocument();
  },
};

export const DetailsClosed: Story = {
  args: { api: spyApi() },
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "German · Deutsch", "Details");
    const dialog = await inDialog();
    await dialog.findByText(LICENCE);
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    await userEvent.click(
      within(canvasElement).getByRole("tab", { name: AVAILABLE_TAB }),
    );
    await expect(
      within(canvasElement).getByRole("tab", { name: AVAILABLE_TAB }),
    ).toHaveAttribute("aria-selected", "true");
  },
};

export const DownloadAgain: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    await openInstalledDialog(canvasElement, "French · français", "Details");
    const dialog = await inDialog();
    await userEvent.click(
      dialog.getByRole("button", { name: "Download again with etymologies" }),
    );
    await expect(args.api.install).toHaveBeenCalledWith(
      "123456",
      "reader-fr",
      true,
    );
  },
};

export const DeleteConfirm: Story = {
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "French · français", "Delete");
    const dialog = await within(document.body).findByRole("alertdialog");
    await within(dialog).findByRole("heading", {
      name: "Delete French · français?",
    });
    await within(dialog).findByText(
      "Remove French · français from Cadmus? You can install it again from its Dictionary source.",
    );
  },
};

export const ConfirmDelete: Story = {
  args: { api: spyApi() },
  play: async ({ args, canvasElement }) => {
    await openInstalledDialog(canvasElement, "French · français", "Delete");
    const dialog = await within(document.body).findByRole("alertdialog");
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Delete" }),
    );
    await expect(args.api.remove).toHaveBeenCalledWith("123456", "reader-fr");
    await waitFor(() =>
      expect(document.querySelector('[role="alertdialog"]')).toBeNull(),
    );
    await userEvent.click(
      within(canvasElement).getByRole("tab", { name: AVAILABLE_TAB }),
    );
    await expect(
      within(canvasElement).getByRole("tab", { name: AVAILABLE_TAB }),
    ).toHaveAttribute("aria-selected", "true");
  },
};

export const ManualDelete: Story = {
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "Spanish", "Delete");
    const dialog = await within(document.body).findByRole("alertdialog");
    await within(dialog).findByText(
      "Cadmus cannot download this Manually added dictionary again.",
    );
    await within(dialog).findByText(
      "Remove Spanish from Cadmus? This is a Manually added dictionary.",
    );
  },
};

export const DeleteRefunded: Story = {
  args: {
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      { dictionaries: [{ ...purchasedFrEs, status: "revoked" }] },
    ),
  },
  play: async ({ canvasElement }) => {
    await openInstalledDialog(canvasElement, "French → Spanish", "Delete");
    const dialog = await within(document.body).findByRole("alertdialog");
    await within(dialog).findByRole("heading", {
      name: "Delete French → Spanish?",
    });
    await within(dialog).findByText(
      "reader.dict no longer offers this dictionary to this installation of Cadmus. You cannot install it again unless you restore or buy it.",
    );
    await expect(
      within(dialog).queryByText(/You can install it again/),
    ).not.toBeInTheDocument();
  },
};
