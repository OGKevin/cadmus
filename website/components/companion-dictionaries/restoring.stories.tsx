import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, screen, userEvent, waitFor, within } from "storybook/test";
import type { Purchases } from "@/lib/companion-reader-dict";
import { inDialog } from "@/lib/story-test";
import {
  type Args,
  RESTORE_CODE,
  NEW_RESTORE_CODE,
  ago,
  connectError,
  paidEsFr,
  paidInstalled,
  healthySources,
  overviewWith,
  fixedOverviewApi,
  purchasedEsFr,
  purchasedFrEs,
  purchasesApiWith,
  pageMeta,
  storyWithControls,
} from "./story-fixtures";

const meta: Meta<Args> = {
  ...pageMeta,
  title: "Companion/Dictionaries/Restoring",
};

export default meta;
type Story = StoryObj<Args>;

export const RestoreWaiting: Story = {
  args: { initialTab: "purchased", purchasesApi: purchasesApiWith() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      (
        await canvas.findAllByRole("button", { name: "Restore a purchase" })
      )[0]!,
    );
    const dialog = await inDialog();
    await dialog.findByRole("heading", { name: "Restore a purchase" });
    await waitFor(() => {
      expect(
        dialog.getByText(
          "Open the link in your purchase email from reader.dict.",
        ),
      ).toBeVisible();
      expect(dialog.getByText("Choose “Add to a device”.")).toBeVisible();
      expect(
        dialog.getByText(
          "Type this code. reader.dict may ask you to name this device.",
        ),
      ).toBeVisible();
      expect(dialog.getByText(RESTORE_CODE)).toBeVisible();
      expect(
        dialog.getByText(
          /If this installation of Cadmus already has everything from the order, nothing changes here and you can close this window\./,
        ),
      ).toBeVisible();
    });
    await expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);
    await expect(args.purchasesApi.startRestore).toHaveBeenCalledWith("123456");
  },
};

export const RestoreNewCode: Story = {
  args: { initialTab: "purchased", purchasesApi: purchasesApiWith() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      (
        await canvas.findAllByRole("button", { name: "Restore a purchase" })
      )[0]!,
    );
    const dialog = await inDialog();
    await dialog.findByText(RESTORE_CODE);
    await userEvent.click(
      dialog.getByRole("button", { name: "Get a new code" }),
    );
    await dialog.findByText(NEW_RESTORE_CODE);
    await expect(args.purchasesApi.startRestore).toHaveBeenNthCalledWith(
      1,
      "123456",
    );
    await expect(args.purchasesApi.startRestore).toHaveBeenNthCalledWith(
      2,
      "123456",
    );
  },
};

export const RestoreFound: Story = {
  args: { initialTab: "purchased", purchasesApi: purchasesApiWith() },
  render: storyWithControls((api) => [
    {
      label: "(story) simulate entered code",
      run: () => api.markRestoreFound(paidEsFr.id),
    },
  ]),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      (
        await canvas.findAllByRole("button", { name: "Restore a purchase" })
      )[0]!,
    );
    const dialog = await inDialog();
    await dialog.findByText(RESTORE_CODE);
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate entered code",
        hidden: true,
      }),
    );
    await dialog.findByRole("heading", { name: "Purchase restored" });
    await waitFor(() => {
      expect(
        dialog.getByText("These dictionaries are ready to install:"),
      ).toBeVisible();
      expect(dialog.getByText("Spanish → French")).toBeVisible();
    });
    await expect(
      dialog.queryByText(
        "These dictionaries are installed and get updates again:",
      ),
    ).not.toBeInTheDocument();
    await userEvent.click(
      dialog.getByRole("button", { name: "Show purchased" }),
    );
    await waitFor(() =>
      expect(canvas.getByRole("tab", { name: "Purchased 1" })).toHaveAttribute(
        "aria-selected",
        "true",
      ),
    );
    await expect(canvas.getByText("Spanish → French")).toBeVisible();
  },
};

export const RestoreExpired: Story = {
  args: { initialTab: "purchased", purchasesApi: purchasesApiWith() },
  render: storyWithControls((api) => [
    {
      label: "(story) simulate expired code",
      run: () => api.markRestoreExpired(),
    },
  ]),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      (
        await canvas.findAllByRole("button", { name: "Restore a purchase" })
      )[0]!,
    );
    const dialog = await inDialog();
    await dialog.findByText(RESTORE_CODE);
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate expired code",
        hidden: true,
      }),
    );
    await dialog.findByRole("heading", { name: "This code has expired" });
    await expect(
      dialog.getByText("No new dictionaries were added with it."),
    ).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Get a new code" }),
    ).toBeVisible();
  },
};

export const RestoreOneOfTwo: Story = {
  args: {
    initialTab: "purchased",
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
  render: storyWithControls((api) => [
    {
      label: "(story) simulate entered code",
      run: () => api.markRestoreFound(paidEsFr.id),
    },
  ]),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 2" });
    const esRow = canvas.getByText("Spanish → French").closest("tr");
    if (!esRow) throw new Error("Spanish → French row not found");
    await userEvent.click(
      within(esRow).getByRole("button", { name: "Restore" }),
    );
    const dialog = await inDialog();
    await dialog.findByText(RESTORE_CODE);
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate entered code",
        hidden: true,
      }),
    );
    await dialog.findByRole("heading", { name: "Purchase restored" });
    await expect(dialog.getByText("Spanish → French")).toBeVisible();
    await userEvent.click(
      dialog.getByRole("button", { name: "Show purchased" }),
    );
    await waitFor(() =>
      expect(canvas.getByRole("tab", { name: "Purchased 2" })).toHaveAttribute(
        "aria-selected",
        "true",
      ),
    );
    const restoredRow = canvas.getByText("Spanish → French").closest("tr");
    const remainingRow = canvas.getByText("French → Spanish").closest("tr");
    if (!restoredRow || !remainingRow) {
      throw new Error("restored rows not found");
    }
    await expect(
      within(restoredRow).getByRole("button", { name: "Install" }),
    ).toBeVisible();
    await expect(
      within(restoredRow).queryByText("Needs restoring"),
    ).not.toBeInTheDocument();
    await expect(
      within(remainingRow).getByText("Needs restoring"),
    ).toBeVisible();
    await expect(
      within(remainingRow).getByText(
        "Restore it with the link in your purchase email.",
      ),
    ).toBeVisible();
    await expect(
      within(remainingRow).getByRole("button", { name: "Restore" }),
    ).toBeVisible();
  },
};

export const RestoreInstalledAndNotInstalled: Story = {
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
  render: storyWithControls((api) => [
    {
      label: "(story) simulate entered code",
      run: () => api.markRestoreFound([paidEsFr.id, purchasedFrEs.id]),
    },
  ]),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: "Purchased 2" });
    const esRow = canvas.getByText("Spanish → French").closest("tr");
    if (!esRow) throw new Error("Spanish → French row not found");
    await userEvent.click(
      within(esRow).getByRole("button", { name: "Restore" }),
    );
    const dialog = await inDialog();
    await dialog.findByText(RESTORE_CODE);
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate entered code",
        hidden: true,
      }),
    );
    await dialog.findByRole("heading", { name: "Purchase restored" });
    await waitFor(() => {
      expect(
        dialog.getByText("These dictionaries are ready to install:"),
      ).toBeVisible();
      expect(dialog.getByText("Spanish → French")).toBeVisible();
      expect(
        dialog.getByText(
          "These dictionaries are installed and get updates again:",
        ),
      ).toBeVisible();
      expect(dialog.getByText("French → Spanish")).toBeVisible();
    });
  },
};

export const RestoreConnectionFailure: Story = {
  args: {
    initialTab: "purchased",
    purchasesApi: purchasesApiWith({
      startRestore: fn(async () => {
        throw new TypeError("Failed to fetch");
      }),
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      (
        await canvas.findAllByRole("button", { name: "Restore a purchase" })
      )[0]!,
    );
    const dialog = await inDialog();
    await dialog.findByText("Cadmus could not be reached");
    await waitFor(() =>
      expect(
        dialog.getByText("Check that Companion is still on and try again."),
      ).toBeVisible(),
    );
    await expect(
      dialog.queryByText(/Nothing was charged/),
    ).not.toBeInTheDocument();
  },
};

export const RestoreRejected: Story = {
  args: {
    initialTab: "purchased",
    purchasesApi: purchasesApiWith({
      startRestore: fn(async () => {
        throw connectError("token rejected", "permission_denied");
      }),
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      (
        await canvas.findAllByRole("button", { name: "Restore a purchase" })
      )[0]!,
    );
    const dialog = await inDialog();
    await dialog.findByText(
      "reader.dict no longer recognizes this installation of Cadmus",
    );
    await expect(
      dialog.getByText("Try again to get a code with a new license."),
    ).toBeVisible();
    await expect(
      dialog.queryByText(/Restore your earlier purchases first/),
    ).not.toBeInTheDocument();
    await expect(
      dialog.getByRole("button", { name: "Try again" }),
    ).toBeVisible();
  },
};

function lateReadFixture() {
  const before: Purchases = {
    dictionaries: [],
    pending: [],
    restore: null,
    licenseRejected: false,
  };
  let current = before;
  let hold = false;
  let held: PromiseWithResolvers<Purchases> | null = null;
  const api = purchasesApiWith({
    getPurchases: () => {
      if (!hold) return Promise.resolve(current);
      hold = false;
      held = Promise.withResolvers<Purchases>();
      return held.promise;
    },
    startRestore: async () => {
      current = {
        ...before,
        restore: { code: RESTORE_CODE, expires: ago(-30) },
      };
      return current;
    },
  });
  return {
    api,
    holdNextRead: () => {
      hold = true;
    },
    isHolding: () => held !== null,
    /** Answers the waiting read with the purchases from before the restore. */
    answerHeldRead: async () => {
      if (!held) throw new Error("no read is waiting");
      held.resolve(before);
      await held.promise;
    },
    reset: () => {
      current = before;
      hold = false;
      held = null;
    },
  };
}

const lateRead = lateReadFixture();

export const RestoreLateRead: Story = {
  args: { initialTab: "available", purchasesApi: lateRead.api },
  beforeEach: lateRead.reset,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const refresh = await canvas.findByRole("button", { name: "Refresh" });
    await waitFor(() => expect(refresh).toBeEnabled());
    lateRead.holdNextRead();
    await userEvent.click(refresh);
    await waitFor(() => expect(lateRead.isHolding()).toBe(true));
    await userEvent.click(canvas.getByRole("tab", { name: "Purchased 0" }));
    await userEvent.click(
      canvas.getAllByRole("button", { name: "Restore a purchase" })[0]!,
    );
    const dialog = await inDialog();
    await dialog.findByText(RESTORE_CODE);
    await lateRead.answerHeldRead();
    await new Promise(requestAnimationFrame);
    await waitFor(() => expect(dialog.getByText(RESTORE_CODE)).toBeVisible());
  },
};

export const RestoreOldCodeAfterFailure: Story = {
  args: {
    initialTab: "purchased",
    purchasesApi: purchasesApiWith(
      {
        startRestore: fn(async () => {
          throw new TypeError("Failed to fetch");
        }),
      },
      { restore: { code: RESTORE_CODE, expires: ago(-30) } },
    ),
  },
  render: storyWithControls((api) => [
    {
      label: "(story) simulate entered code",
      run: () => api.markRestoreFound(paidEsFr.id),
    },
  ]),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      (
        await canvas.findAllByRole("button", { name: "Restore a purchase" })
      )[0]!,
    );
    const dialog = await inDialog();
    await userEvent.click(
      await dialog.findByRole("button", { name: "Get a new code" }),
    );
    await dialog.findByText("Cadmus could not be reached");
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate entered code",
        hidden: true,
      }),
    );
    await dialog.findByRole("heading", { name: "Purchase restored" });
  },
};

export const RestoreNothing: Story = {
  args: {
    initialTab: "purchased",
    purchasesApi: purchasesApiWith(
      {
        startRestore: fn(async () => ({
          dictionaries: [purchasedEsFr],
          pending: [],
          restore: null,
          licenseRejected: false,
        })),
      },
      { dictionaries: [purchasedEsFr] },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Restore a purchase" }),
    );
    const dialog = await inDialog();
    await dialog.findByRole("heading", { name: "Nothing to restore" });
    await waitFor(() =>
      expect(
        dialog.getByText(
          "reader.dict has no other dictionaries for this installation of Cadmus.",
        ),
      ).toBeVisible(),
    );
    await expect(
      dialog.queryByText("This code has expired"),
    ).not.toBeInTheDocument();
  },
};
