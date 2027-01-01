import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, screen, userEvent, waitFor, within } from "storybook/test";
import { READER_DICT_SUPPORT_URL } from "@/lib/companion-reader-dict";
import { inDialog } from "@/lib/story-test";
import { CompanionDictionaries } from "./index";
import {
  type Args,
  PURCHASE_ORDER,
  RESTORE_CODE,
  AVAILABLE_TAB,
  bundledFrench,
  connectError,
  frenchInstalled,
  paidInstalled,
  healthySources,
  overviewWith,
  fixedOverviewApi,
  purchasedEsFr,
  purchasedFrEs,
  refundedAllFr,
  purchasesApiWith,
  pageMeta,
  storyWithControls,
} from "./story-fixtures";

const meta: Meta<Args> = {
  ...pageMeta,
  title: "Companion/Dictionaries/Purchased",
};

export default meta;
type Story = StoryObj<Args>;

export const Purchased: Story = {
  args: {
    initialTab: "purchased",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [purchasedEsFr, purchasedFrEs, refundedAllFr],
      },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 3" });
    const esRow = canvas.getByText("Spanish → French").closest("tr");
    const frRow = canvas.getByText("French → Spanish").closest("tr");
    const refundedRow = canvas.getByText("Universal → French").closest("tr");
    if (!esRow || !frRow || !refundedRow) {
      throw new Error("purchased rows not found");
    }
    await expect(
      within(esRow).getByRole("button", { name: "Install" }),
    ).toBeVisible();
    await expect(within(esRow).getByText(PURCHASE_ORDER)).toBeVisible();
    await expect(within(frRow).getByText("Installed")).toBeVisible();
    await expect(within(refundedRow).getByText("Refunded")).toBeVisible();
    await expect(
      within(refundedRow).getByText(
        "You can no longer install this dictionary. To get it back, buy it again.",
      ),
    ).toBeVisible();
  },
};

export const PhonePurchased: Story = {
  args: {
    frame: "phone",
    initialTab: "purchased",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [purchasedEsFr, purchasedFrEs, refundedAllFr],
      },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 3" });
    await expect(canvas.queryByRole("table")).not.toBeInTheDocument();
    await expect(canvas.getByText("Spanish → French")).toBeVisible();
    await expect(
      canvas.getByText(`Bilingual · order ${PURCHASE_ORDER}`),
    ).toBeVisible();
    await expect(canvas.getByText("Refunded")).toBeVisible();
  },
};

export const PurchasedNotInstallable: Story = {
  args: {
    initialTab: "purchased",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [
          { ...purchasedEsFr, status: "unspecified" },
          { ...purchasedFrEs, status: "revoked" },
          refundedAllFr,
        ],
      },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 3" });
    const unknownRow = canvas.getByText("Spanish → French").closest("tr");
    const installedRow = canvas.getByText("French → Spanish").closest("tr");
    if (!unknownRow || !installedRow) {
      throw new Error("purchased rows not found");
    }
    await expect(within(unknownRow).getByText("Unknown status")).toBeVisible();
    await expect(
      within(unknownRow).getByText(
        "reader.dict sent a status that this version of Cadmus does not know, so you cannot install this dictionary for now.",
      ),
    ).toBeVisible();
    await expect(within(installedRow).getByText("Refunded")).toBeVisible();
    await expect(
      within(installedRow).getByText(
        "The installed copy keeps working, but gets no more updates.",
      ),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "Install" }),
    ).not.toBeInTheDocument();
  },
};

export const PurchasedEmpty: Story = {
  args: { initialTab: "purchased" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 0" });
    await expect(canvas.getByText("Nothing purchased yet")).toBeVisible();
    await expect(
      canvas.getByText(
        "Bought one before, on the website or on another device? Restore it with the link in your purchase email.",
      ),
    ).toBeVisible();
    await expect(
      canvas.getAllByRole("button", { name: "Restore a purchase" }).length,
    ).toBeGreaterThan(0);
    await expect(
      canvas.getByRole("button", { name: "Browse paid dictionaries" }),
    ).toBeVisible();
  },
};

export const BrowsePaid: Story = {
  args: { initialTab: "purchased" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", {
        name: "Browse paid dictionaries",
      }),
    );
    await waitFor(() =>
      expect(canvas.getByRole("tab", { name: AVAILABLE_TAB })).toHaveAttribute(
        "aria-selected",
        "true",
      ),
    );
    await expect(
      canvas.getByText("Showing 4 of 4 dictionaries, free first"),
    ).toBeVisible();
    await expect(canvas.getByText("Spanish → French")).toBeVisible();
    await expect(
      canvas.queryByText("French · français"),
    ).not.toBeInTheDocument();
  },
};

export const LicenseRejected: Story = {
  args: {
    purchasesApi: purchasesApiWith({}, { licenseRejected: true }),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(
      "reader.dict no longer recognizes this installation of Cadmus",
    );
    await expect(
      canvas.getByText(
        /Installed dictionaries keep working\. Restore your purchases to get updates again\./,
      ),
    ).toBeVisible();
    await expect(canvas.getByText(/with your order number\./)).toBeVisible();
    const support = canvas.getByRole("link", {
      name: "contact reader.dict support",
    });
    await expect(support).toHaveAttribute("href", READER_DICT_SUPPORT_URL);
    await expect(support).toHaveAttribute("target", "_blank");
    await expect(support).toHaveAttribute("rel", "noreferrer");
    await userEvent.click(
      canvas.getByRole("button", { name: "Restore purchases" }),
    );
    const dialog = await inDialog();
    await dialog.findByRole("heading", { name: "Restore a purchase" });
    await expect(args.purchasesApi.startRestore).toHaveBeenCalledOnce();
  },
};

const needsRestoreEntries = [
  { ...purchasedEsFr, status: "needsRestore" as const },
  { ...purchasedFrEs, status: "needsRestore" as const },
  refundedAllFr,
];

export const LicenseRejectedNeedsRestore: Story = {
  args: {
    initialTab: "purchased",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      { licenseRejected: true, dictionaries: needsRestoreEntries },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 3" });
    const esRow = canvas.getByText("Spanish → French").closest("tr");
    const frRow = canvas.getByText("French → Spanish").closest("tr");
    if (!esRow || !frRow) throw new Error("purchased rows not found");
    await expect(within(esRow).getByText("Needs restoring")).toBeVisible();
    await expect(within(esRow).getByText(PURCHASE_ORDER)).toBeVisible();
    await expect(
      within(esRow).getByText(
        "Restore it with the link in your purchase email.",
      ),
    ).toBeVisible();
    await expect(
      within(esRow).queryByText(
        "The installed copy keeps working, but gets no more updates.",
      ),
    ).not.toBeInTheDocument();
    await expect(
      within(esRow).getByRole("button", { name: "Restore" }),
    ).toBeVisible();
    await expect(
      within(esRow).getByRole("button", { name: "Remove" }),
    ).toBeVisible();
    await expect(
      within(esRow).queryByRole("button", { name: "Install" }),
    ).not.toBeInTheDocument();
    await expect(within(frRow).getByText("Needs restoring")).toBeVisible();
    await expect(
      within(frRow).getByText(
        "The installed copy keeps working, but gets no more updates.",
      ),
    ).toBeVisible();
    await expect(
      within(frRow).getByText(
        "Restore it with the link in your purchase email.",
      ),
    ).toBeVisible();
    await expect(
      within(frRow).queryByRole("button", { name: "Install" }),
    ).not.toBeInTheDocument();
    const refundedRow = canvas.getByText("Universal → French").closest("tr");
    if (!refundedRow) throw new Error("refunded row not found");
    await expect(within(refundedRow).getByText("Refunded")).toBeVisible();
    await expect(
      within(refundedRow).queryByRole("button", { name: "Restore" }),
    ).not.toBeInTheDocument();
  },
};

export const PhoneLicenseRejectedNeedsRestore: Story = {
  args: {
    frame: "phone",
    initialTab: "purchased",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      { licenseRejected: true, dictionaries: needsRestoreEntries },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 3" });
    const bannerText = canvas.getByText(/Installed dictionaries keep working/);
    const bannerButton = canvas.getByRole("button", {
      name: "Restore purchases",
    });
    expect(bannerButton.getBoundingClientRect().top).toBeGreaterThanOrEqual(
      bannerText.getBoundingClientRect().bottom,
    );
    await expect(canvas.queryByRole("table")).not.toBeInTheDocument();
    const esCard = canvas.getByText("Spanish → French").closest("li");
    const frCard = canvas.getByText("French → Spanish").closest("li");
    if (!esCard || !frCard) throw new Error("purchased cards not found");
    await expect(within(esCard).getByText("Needs restoring")).toBeVisible();
    await expect(
      within(esCard).getByText(`Bilingual · order ${PURCHASE_ORDER}`),
    ).toBeVisible();
    await expect(
      within(esCard).getByText(
        "Restore it with the link in your purchase email.",
      ),
    ).toBeVisible();
    await expect(
      within(esCard).queryByText(
        "The installed copy keeps working, but gets no more updates.",
      ),
    ).not.toBeInTheDocument();
    await expect(
      within(esCard).getByRole("button", { name: "Restore" }),
    ).toBeVisible();
    await expect(
      within(esCard).getByRole("button", { name: "Remove" }),
    ).toBeVisible();
    await expect(
      within(esCard).queryByRole("button", { name: "Install" }),
    ).not.toBeInTheDocument();
    await expect(
      within(frCard).getByText(
        "The installed copy keeps working, but gets no more updates.",
      ),
    ).toBeVisible();
    await expect(
      within(frCard).getByText(
        "Restore it with the link in your purchase email.",
      ),
    ).toBeVisible();
    await expect(
      within(frCard).getByRole("button", { name: "Restore" }),
    ).toBeVisible();
    await expect(
      within(frCard).getByRole("button", { name: "Remove" }),
    ).toBeVisible();
  },
};

export const FreeBundleNeedsRestore: Story = {
  args: {
    initialTab: "purchased",
    api: fixedOverviewApi(overviewWith([frenchInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      {
        licenseRejected: true,
        dictionaries: [{ ...bundledFrench, status: "needsRestore" }],
      },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 1" });
    const row = canvas.getByText("French · français").closest("tr");
    if (!row) throw new Error("purchased French row not found");
    await expect(within(row).getByText("Needs restoring")).toBeVisible();
    await expect(
      within(row).getByText(
        "This dictionary is free. The installed copy keeps getting updates.",
      ),
    ).toBeVisible();
    await expect(
      within(row).queryByText(
        "Restore it with the link in your purchase email.",
      ),
    ).not.toBeInTheDocument();
    await expect(
      within(row).queryByText(
        "The installed copy keeps working, but gets no more updates.",
      ),
    ).not.toBeInTheDocument();
    await expect(
      within(row).getByRole("button", { name: "Restore" }),
    ).toBeVisible();
    await expect(
      within(row).getByRole("button", { name: "Remove" }),
    ).toBeVisible();
  },
};

export const FreeBundleNeedsRestoreNotInstalled: Story = {
  args: {
    initialTab: "purchased",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      {
        licenseRejected: true,
        dictionaries: [{ ...bundledFrench, status: "needsRestore" }],
      },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 1" });
    const row = canvas.getByText("French · français").closest("tr");
    if (!row) throw new Error("purchased French row not found");
    await expect(within(row).getByText("Needs restoring")).toBeVisible();
    await expect(
      within(row).getByText(
        "This dictionary is free. You can install it from Available without restoring it.",
      ),
    ).toBeVisible();
    await expect(
      within(row).queryByText(
        "Restore it with the link in your purchase email.",
      ),
    ).not.toBeInTheDocument();
    await expect(
      within(row).queryByText(
        "This dictionary is free. The installed copy keeps getting updates.",
      ),
    ).not.toBeInTheDocument();
    await expect(
      within(row).getByRole("button", { name: "Restore" }),
    ).toBeVisible();
    await expect(
      within(row).getByRole("button", { name: "Remove" }),
    ).toBeVisible();
  },
};

export const NeedsRestoreWithoutPendingRestore: Story = {
  args: {
    initialTab: "purchased",
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [{ ...purchasedEsFr, status: "needsRestore" }],
      },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Some purchases still need restoring");
    await expect(
      canvas.getByText(
        /Restore each order with the link in its purchase email\. If that does not work,/,
      ),
    ).toBeVisible();
    const support = canvas.getByRole("link", {
      name: "contact reader.dict support",
    });
    await expect(support).toHaveAttribute("href", READER_DICT_SUPPORT_URL);
    await expect(support).toHaveAttribute("target", "_blank");
    await expect(support).toHaveAttribute("rel", "noreferrer");
    await expect(
      canvas.queryByText(
        "reader.dict no longer recognizes this installation of Cadmus",
      ),
    ).not.toBeInTheDocument();
    await expect(
      canvas.getByRole("button", { name: "Restore purchases" }),
    ).toBeVisible();
  },
};

export const NeedsRestoreAfterRestoreCode: Story = {
  args: {
    initialTab: "purchased",
    purchasesApi: purchasesApiWith(
      {},
      {
        licenseRejected: true,
        dictionaries: [
          { ...purchasedEsFr, status: "needsRestore" },
          { ...purchasedFrEs, status: "needsRestore" },
        ],
      },
    ),
  },
  render: storyWithControls((api) => [
    {
      label: "(story) simulate expired code",
      run: () => api.markRestoreExpired(),
    },
  ]),
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(
      "reader.dict no longer recognizes this installation of Cadmus",
    );
    await userEvent.click(
      canvas.getByRole("button", { name: "Restore purchases" }),
    );
    const dialog = await inDialog();
    await dialog.findByText(RESTORE_CODE);
    await userEvent.click(dialog.getByRole("button", { name: "Close" }));
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    await waitFor(() =>
      expect(
        canvas.getByText("Some purchases still need restoring"),
      ).toBeVisible(),
    );
    await expect(
      canvas.getByText(
        /Restore each order with the link in its purchase email\. If that does not work,/,
      ),
    ).toBeVisible();
    await expect(
      canvas.queryByText(
        "reader.dict no longer recognizes this installation of Cadmus",
      ),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Restore purchases" }),
    ).not.toBeInTheDocument();
    const pendingHeading = canvas.getByRole("heading", { name: "In progress" });
    const pending = pendingHeading.closest("section");
    if (!pending) throw new Error("pending purchases panel not found");
    await expect(
      within(pending).getByRole("button", { name: "Show code" }),
    ).toBeVisible();
    await expect(args.purchasesApi.startRestore).toHaveBeenCalledWith("123456");
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate expired code",
        hidden: true,
      }),
    );
    await waitFor(() =>
      expect(
        canvas.getByRole("button", { name: "Restore purchases" }),
      ).toBeVisible(),
    );
    await expect(
      canvas.queryByText("Some purchases still need restoring"),
    ).toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Show code" }),
    ).not.toBeInTheDocument();
  },
};

export const NeedsRestoreBannerUntilRestored: Story = {
  args: {
    initialTab: "purchased",
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [{ ...purchasedEsFr, status: "needsRestore" }],
      },
    ),
  },
  render: storyWithControls((api) => [
    {
      label: "(story) simulate entered code",
      run: () => api.markRestoreFound(purchasedEsFr.id),
    },
  ]),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Some purchases still need restoring");
    const row = canvas.getByText("Spanish → French").closest("tr");
    if (!row) throw new Error("Spanish → French row not found");
    await userEvent.click(within(row).getByRole("button", { name: "Restore" }));
    const dialog = await inDialog();
    await dialog.findByText(RESTORE_CODE);
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate entered code",
        hidden: true,
      }),
    );
    await waitFor(() =>
      expect(
        canvas.queryByText("Some purchases still need restoring"),
      ).not.toBeInTheDocument(),
    );
  },
};

export const NeedsRestoreBannerUntilRemoved: Story = {
  args: {
    initialTab: "purchased",
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [{ ...purchasedEsFr, status: "needsRestore" }],
      },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Some purchases still need restoring");
    const row = canvas.getByText("Spanish → French").closest("tr");
    if (!row) throw new Error("Spanish → French row not found");
    await userEvent.click(within(row).getByRole("button", { name: "Remove" }));
    const dialog = await within(document.body).findByRole("alertdialog");
    await waitFor(() =>
      expect(
        within(dialog).getByRole("heading", {
          name: "Remove Spanish → French from the list?",
        }),
      ).toBeVisible(),
    );
    await waitFor(() =>
      expect(
        within(dialog).getByRole("button", { name: "Remove" }),
      ).toBeVisible(),
    );
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Remove" }),
    );
    await waitFor(() =>
      expect(
        canvas.queryByText("Some purchases still need restoring"),
      ).not.toBeInTheDocument(),
    );
  },
};

export const RemoveNeedsRestore: Story = {
  args: {
    initialTab: "purchased",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [
          { ...purchasedEsFr, status: "needsRestore" },
          { ...purchasedFrEs, status: "needsRestore" },
        ],
      },
    ),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 2" });
    const esRow = canvas.getByText("Spanish → French").closest("tr");
    if (!esRow) throw new Error("purchased row not found");
    await userEvent.click(
      within(esRow).getByRole("button", { name: "Remove" }),
    );
    const dialog = await within(document.body).findByRole("alertdialog");
    await within(dialog).findByRole("heading", {
      name: "Remove Spanish → French from the list?",
    });
    await within(dialog).findByText(
      "This only removes the entry in Cadmus. Your purchase at reader.dict and an installed copy stay.",
    );
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Remove" }),
    );
    await waitFor(() =>
      expect(args.purchasesApi.removePurchase).toHaveBeenCalledWith(
        "123456",
        "reader-dict-paid:es-fr",
      ),
    );
    await waitFor(() =>
      expect(canvas.queryByText("Spanish → French")).not.toBeInTheDocument(),
    );
    await expect(canvas.getByText("French → Spanish")).toBeVisible();
    await waitFor(() =>
      expect(document.querySelector('[role="alertdialog"]')).toBeNull(),
    );
  },
};

const LONG_ORDER = "12345678901234567890";

export const PurchasedLongOrderOneLine: Story = {
  args: {
    initialTab: "purchased",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [
          { ...purchasedEsFr, status: "needsRestore", order: LONG_ORDER },
        ],
      },
    ),
  },
  render: ({ frame, ...props }) => (
    <div style={{ width: 1000 }}>
      <CompanionDictionaries key={frame} {...props} />
    </div>
  ),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 1" });
    const row = canvas.getByText("Spanish → French").closest("tr");
    if (!row) throw new Error("Spanish → French row not found");
    const label = within(row).getByText("Needs restoring");
    const restore = within(row).getByRole("button", { name: "Restore" });
    const remove = within(row).getByRole("button", { name: "Remove" });
    const order = within(row).getByText(LONG_ORDER);
    await expect(order).toBeVisible();
    expect(order.textContent).toBe(LONG_ORDER);
    const labelRect = label.getBoundingClientRect();
    const restoreRect = restore.getBoundingClientRect();
    const removeRect = remove.getBoundingClientRect();
    await expect(label).toBeVisible();
    await expect(restore).toBeVisible();
    await expect(remove).toBeVisible();
    expect(labelRect.top).toBeLessThan(restoreRect.bottom);
    expect(restoreRect.top).toBeLessThan(labelRect.bottom);
    expect(restoreRect.top).toBeLessThan(removeRect.bottom);
    expect(removeRect.top).toBeLessThan(restoreRect.bottom);
  },
};

export const RemoveNeedsRestoreFailed: Story = {
  args: {
    initialTab: "purchased",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {
        removePurchase: fn(async () => {
          throw connectError("reader.dict did not answer", "unavailable");
        }),
      },
      {
        dictionaries: [{ ...purchasedEsFr, status: "needsRestore" }],
      },
    ),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 1" });
    const row = canvas.getByText("Spanish → French").closest("tr");
    if (!row) throw new Error("purchased row not found");
    await userEvent.click(within(row).getByRole("button", { name: "Remove" }));
    const dialog = await within(document.body).findByRole("alertdialog");
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Remove" }),
    );
    await waitFor(() =>
      expect(
        within(dialog).getByText("The entry could not be removed"),
      ).toBeVisible(),
    );
    await expect(
      within(dialog).getByText(
        "Check that Companion is still on in Cadmus and try again.",
      ),
    ).toBeVisible();
    await expect(args.purchasesApi.removePurchase).toHaveBeenCalledWith(
      "123456",
      "reader-dict-paid:es-fr",
    );
    await expect(canvas.getByText("Spanish → French")).toBeVisible();
  },
};

function failingPurchasesFixture() {
  let answering = false;
  const api = purchasesApiWith({
    getPurchases: async () => {
      if (!answering) {
        throw connectError("reader.dict did not answer", "unavailable");
      }
      return {
        dictionaries: [purchasedEsFr],
        pending: [],
        restore: null,
        licenseRejected: false,
      };
    },
  });
  return {
    api,
    answer: () => {
      answering = true;
    },
    reset: () => {
      answering = false;
    },
  };
}

const failingPurchases = failingPurchasesFixture();

export const PurchasesNotLoaded: Story = {
  args: {
    initialTab: "purchased",
    initialFrom: "es",
    initialTo: "fr",
    purchasesApi: failingPurchases.api,
  },
  beforeEach: failingPurchases.reset,
  render: storyWithControls(() => [
    { label: "(story) let purchases load", run: failingPurchases.answer },
  ]),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Could not load your purchases.");
    await expect(
      canvas.queryByText("Nothing purchased yet"),
    ).not.toBeInTheDocument();
    await expect(
      canvas.getByRole("button", { name: "Restore a purchase" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("tab", { name: "Purchased" }),
    ).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("tab", { name: AVAILABLE_TAB }));
    await expect(canvas.getByText("€4.99")).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "Buy" }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) let purchases load",
        hidden: true,
      }),
    );
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await waitFor(() =>
      expect(
        canvas.queryByText("Could not load your purchases."),
      ).not.toBeInTheDocument(),
    );
    await expect(
      canvas.getByRole("button", { name: "Buy" }),
    ).toBeInTheDocument();
    await userEvent.click(canvas.getByRole("tab", { name: "Purchased 1" }));
    await expect(canvas.getByText("Spanish → French")).toBeVisible();
  },
};
