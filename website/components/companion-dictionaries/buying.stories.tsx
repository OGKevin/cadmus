import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, screen, userEvent, waitFor, within } from "storybook/test";
import { inDialog } from "@/lib/story-test";
import {
  type Args,
  PURCHASE_CODE,
  PURCHASE_URL,
  NEW_PURCHASE_CODE,
  NEW_PURCHASE_URL,
  RESTORE_CODE,
  PURCHASE_ORDER,
  connectError,
  paidEsFr,
  spyApi,
  pendingEsFr,
  purchasesApiWith,
  pageMeta,
  availableRow,
  openBuy,
  storyWithControls,
} from "./story-fixtures";

const meta: Meta<Args> = {
  ...pageMeta,
  title: "Companion/Dictionaries/Buying",
};

export default meta;
type Story = StoryObj<Args>;

export const PendingAfterReload: Story = {
  args: {
    purchasesApi: purchasesApiWith({}, { pending: [pendingEsFr] }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const heading = await canvas.findByRole("heading", {
      name: "In progress",
    });
    const panel = heading.closest("section");
    if (!panel) throw new Error("pending purchases panel not found");
    const tabs = canvas.getByRole("tablist");
    expect(
      panel.compareDocumentPosition(tabs) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    await expect(within(panel).getByText("Spanish → French")).toBeVisible();
    await expect(
      within(panel).getByText(
        `Waiting for your payment · code ${PURCHASE_CODE}`,
      ),
    ).toBeVisible();
    await userEvent.click(
      within(panel).getByRole("button", { name: "Show payment" }),
    );
    const dialog = await inDialog();
    await dialog.findByRole("heading", {
      name: "Pay for Spanish → French",
    });
    await waitFor(() => expect(dialog.getByText(PURCHASE_CODE)).toBeVisible());
    await expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);
  },
};

export const PaymentLink: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    purchasesApi: purchasesApiWith(),
  },
  play: async ({ canvasElement }) => {
    const dialog = await openBuy(canvasElement, "Spanish → French");
    await dialog.findByText(PURCHASE_CODE);
    const link = dialog.getByRole("link", { name: "Open payment page" });
    await expect(link).toHaveAttribute("href", PURCHASE_URL);
    await expect(link).toHaveAttribute("target", "_blank");
    expect(link.getAttribute("rel")?.split(" ")).toContain("noopener");
  },
};

export const UnsafePaymentLink: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    purchasesApi: purchasesApiWith({}, { purchaseUrl: "javascript:alert(1)" }),
  },
  play: async ({ canvasElement }) => {
    const dialog = await openBuy(canvasElement, "Spanish → French");
    await dialog.findByText(PURCHASE_CODE);
    await expect(
      dialog.queryByRole("link", { name: "Open payment page" }),
    ).not.toBeInTheDocument();
    await expect(
      dialog.getByText(
        "The payment page address is not safe, so it cannot be opened.",
      ),
    ).toBeVisible();
  },
};

export const BuyPaidInstall: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    api: spyApi(),
    purchasesApi: purchasesApiWith(),
  },
  render: storyWithControls((api) => [
    {
      label: "(story) simulate payment",
      run: () => api.markPaid(paidEsFr.id),
    },
  ]),
  play: async ({ args, canvasElement }) => {
    const dialog = await openBuy(canvasElement, "Spanish → French");
    await dialog.findByText(PURCHASE_CODE);
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate payment",
        hidden: true,
      }),
    );
    await dialog.findByRole("heading", {
      name: "Spanish → French is yours",
    });
    await userEvent.click(
      dialog.getByRole("radio", { name: /With etymologies/ }),
    );
    await userEvent.click(dialog.getByRole("button", { name: "Install" }));
    await waitFor(() =>
      expect(args.api.install).toHaveBeenCalledWith(
        "123456",
        "reader-dict-paid:es-fr",
        true,
      ),
    );
  },
};

export const BuyPaidLater: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    api: spyApi(),
    purchasesApi: purchasesApiWith(),
  },
  render: storyWithControls((api) => [
    {
      label: "(story) simulate payment",
      run: () => api.markPaid(paidEsFr.id),
    },
  ]),
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const dialog = await openBuy(canvasElement, "Spanish → French");
    await dialog.findByText(PURCHASE_CODE);
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate payment",
        hidden: true,
      }),
    );
    await dialog.findByRole("heading", {
      name: "Spanish → French is yours",
    });
    await userEvent.click(dialog.getByRole("button", { name: "Later" }));
    await expect(args.api.install).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(document.querySelector('[role="dialog"]')).toBeNull(),
    );
    await userEvent.click(
      await canvas.findByRole("tab", { name: "Purchased 1" }),
    );
    await expect(canvas.getByText("Spanish → French")).toBeVisible();
    await expect(canvas.getByText(PURCHASE_ORDER)).toBeVisible();
  },
};

export const BuyCancelled: Story = {
  args: { initialTab: "available", initialFrom: "es", initialTo: "fr" },
  play: async ({ args, canvasElement }) => {
    await userEvent.click(
      availableRow(canvasElement, "Spanish → French").getByRole("button", {
        name: "Buy",
      }),
    );
    const dialog = await inDialog();
    await dialog.findByRole("heading", { name: "Buy Spanish → French" });
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await expect(args.purchasesApi.startPurchase).not.toHaveBeenCalled();
  },
};

export const BuyExpiredNewCode: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    api: spyApi(),
    purchasesApi: purchasesApiWith(),
  },
  render: storyWithControls((api) => [
    {
      label: "(story) simulate expired code",
      run: () => api.markExpired(paidEsFr.id),
    },
  ]),
  play: async ({ args, canvasElement }) => {
    const dialog = await openBuy(canvasElement, "Spanish → French");
    await dialog.findByText(PURCHASE_CODE);
    await userEvent.click(
      screen.getByRole("button", {
        name: "(story) simulate expired code",
        hidden: true,
      }),
    );
    await dialog.findByRole("heading", { name: "This code has expired" });
    await userEvent.click(
      dialog.getByRole("button", { name: "Get a new code" }),
    );
    await waitFor(() =>
      expect(args.purchasesApi.startPurchase).toHaveBeenCalledTimes(2),
    );
    await dialog.findByText(NEW_PURCHASE_CODE);
    await expect(
      dialog.getByRole("link", { name: "Open payment page" }),
    ).toHaveAttribute("href", NEW_PURCHASE_URL);
  },
};

export const BuyUnreachable: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    purchasesApi: purchasesApiWith({
      startPurchase: fn(async () => {
        throw connectError("reader.dict did not answer", "unavailable");
      }),
    }),
  },
  play: async ({ args, canvasElement }) => {
    const dialog = await openBuy(canvasElement, "Spanish → French");
    await dialog.findByText("reader.dict could not be reached");
    await expect(
      dialog.getByText(
        "Nothing was charged. Check that Cadmus is connected to Wi-Fi and try again.",
      ),
    ).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Try again" }),
    ).toBeVisible();
    await expect(args.purchasesApi.startPurchase).toHaveBeenCalledOnce();
  },
};

export const BuyConnectionFailure: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    purchasesApi: purchasesApiWith({
      startPurchase: fn(async () => {
        throw new TypeError("Failed to fetch");
      }),
    }),
  },
  play: async ({ args, canvasElement }) => {
    const dialog = await openBuy(canvasElement, "Spanish → French");
    await dialog.findByText("Cadmus could not be reached");
    await expect(
      dialog.getByText(
        "Nothing was charged. Check that Companion is still on and try again.",
      ),
    ).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Try again" }),
    ).toBeVisible();
    await expect(args.purchasesApi.startPurchase).toHaveBeenCalledOnce();
  },
};

export const BuyServiceFailure: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    purchasesApi: purchasesApiWith({
      startPurchase: fn(async () => {
        throw connectError("reader.dict answered with an error", "internal");
      }),
    }),
  },
  play: async ({ args, canvasElement }) => {
    const dialog = await openBuy(canvasElement, "Spanish → French");
    await dialog.findByText("reader.dict could not do this now");
    await expect(
      dialog.getByText("Nothing was charged. Try again later."),
    ).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Try again" }),
    ).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeVisible();
    await expect(args.purchasesApi.startPurchase).toHaveBeenCalledOnce();
  },
};

export const BuyNoKey: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    purchasesApi: purchasesApiWith({
      startPurchase: fn(async () => {
        throw connectError("encryption is unavailable", "failed_precondition");
      }),
    }),
  },
  play: async ({ canvasElement }) => {
    const dialog = await openBuy(canvasElement, "Spanish → French");
    await dialog.findByText("Buying is not available");
    await expect(
      dialog.getByText(
        "Cadmus cannot store the license safely, so buying is turned off. Nothing was charged. Restart Cadmus and try again.",
      ),
    ).toBeVisible();
    await expect(
      dialog.queryByRole("button", { name: "Try again" }),
    ).not.toBeInTheDocument();
    await expect(dialog.getByRole("button", { name: "Close" })).toBeVisible();
  },
};

export const BuyRejected: Story = {
  args: {
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
    purchasesApi: purchasesApiWith({
      startPurchase: fn(async () => {
        throw connectError("token rejected", "permission_denied");
      }),
    }),
  },
  play: async ({ args, canvasElement }) => {
    const dialog = await openBuy(canvasElement, "Spanish → French");
    await dialog.findByText(
      "reader.dict no longer recognizes this installation of Cadmus",
    );
    await expect(
      dialog.getByText(
        "Restore your earlier purchases first. If you have none, try again to continue with a new license.",
      ),
    ).toBeVisible();
    await expect(
      dialog.getByRole("button", { name: "Try again" }),
    ).toBeVisible();
    await userEvent.click(
      dialog.getByRole("button", { name: "Restore purchases" }),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("heading", { name: "Buy Spanish → French" }),
      ).not.toBeInTheDocument(),
    );
    const restore = await inDialog();
    await restore.findByRole("heading", { name: "Restore a purchase" });
    await restore.findByText(RESTORE_CODE);
    await expect(args.purchasesApi.startRestore).toHaveBeenCalledWith("123456");
  },
};
