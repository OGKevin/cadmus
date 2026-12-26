import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, screen, userEvent, within } from "storybook/test";
import { inDialog } from "@/lib/story-test";
import {
  type Args,
  AVAILABLE_COUNT,
  AVAILABLE_TAB,
  PAGE_SIZE,
  SHOW_MORE_STEP,
  paidInstalled,
  healthySources,
  overviewWith,
  fixedOverviewApi,
  bundledFrench,
  purchasedEsFr,
  purchasedFrEs,
  purchasesApiWith,
  pageMeta,
} from "./story-fixtures";

const meta: Meta<Args> = {
  ...pageMeta,
  title: "Companion/Dictionaries/Available",
};

export default meta;
type Story = StoryObj<Args>;

export const Available: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(canvas.getByText("French · français")).toBeVisible();
    await expect(canvas.getByText("German · Deutsch")).toBeVisible();
    await expect(canvas.getByText("142,000")).toBeVisible();
    await expect(
      canvas.queryByRole("columnheader", { name: "Size" }),
    ).toBeNull();
    await expect(
      canvas.getByRole("columnheader", { name: "Price" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("combobox", { name: "Dictionary source" }),
    ).toBeVisible();
    await expect(
      canvas.getByText(
        `Showing ${PAGE_SIZE} of ${AVAILABLE_COUNT} dictionaries, free first`,
      ),
    ).toBeVisible();
    await expect(
      canvas.queryByText("Spanish → French"),
    ).not.toBeInTheDocument();
    await userEvent.click(
      canvas.getByRole("button", { name: `Show ${SHOW_MORE_STEP} more` }),
    );
    await userEvent.click(
      canvas.getByRole("button", { name: `Show ${SHOW_MORE_STEP} more` }),
    );
    await userEvent.click(
      canvas.getByRole("button", {
        name: `Show ${AVAILABLE_COUNT - PAGE_SIZE * 3} more`,
      }),
    );
    await expect(
      canvas.getByText(
        `Showing ${AVAILABLE_COUNT} of ${AVAILABLE_COUNT} dictionaries, free first`,
      ),
    ).toBeVisible();
    const freeRow = canvas
      .getByRole("button", { name: "French · français" })
      .closest("tr");
    const paidRow = canvas
      .getByRole("button", { name: "Spanish → French" })
      .closest("tr");
    if (!freeRow || !paidRow) throw new Error("expected free and paid rows");
    expect(
      freeRow.compareDocumentPosition(paidRow) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    await expect(canvas.getAllByText("€4.99").length).toBeGreaterThan(0);
    await expect(
      within(paidRow).getByRole("button", { name: "Buy" }),
    ).toBeVisible();
  },
};

export const PhoneAvailable: Story = {
  args: {
    frame: "phone",
    initialTab: "available",
    initialFrom: "es",
    initialTo: "fr",
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(canvas.getByLabelText("From language")).toBeVisible();
    await expect(canvas.getByLabelText("To language")).toBeVisible();
    await expect(canvas.queryByRole("table")).not.toBeInTheDocument();
    await expect(canvas.getByText("Spanish → French")).toBeVisible();
    await expect(canvas.getByText("Universal → French")).toBeVisible();
    await expect(canvas.getAllByText("€4.99").length).toBeGreaterThan(0);
  },
};

export const Search: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.type(
      await canvas.findByRole("textbox", { name: "Search dictionaries" }),
      "fran",
    );
    await expect(
      canvas.getByText("Showing 1 of 1 dictionaries, free first"),
    ).toBeVisible();
    await expect(canvas.getByText("French · français")).toBeVisible();
    await expect(
      canvas.queryByText("German · Deutsch"),
    ).not.toBeInTheDocument();
  },
};

export const FromSpanishToFrench: Story = {
  args: { initialTab: "available", initialFrom: "es", initialTo: "fr" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(
      canvas.getByRole("combobox", { name: "From language" }),
    ).toHaveValue("Spanish");
    await expect(
      canvas.getByRole("combobox", { name: "To language" }),
    ).toHaveValue("French");
    await expect(
      canvas.getByText("Showing 2 of 2 dictionaries, free first"),
    ).toBeVisible();
    await expect(canvas.getByText("Spanish → French")).toBeVisible();
    await expect(canvas.getByText("Universal → French")).toBeVisible();
    await expect(
      canvas.queryByText("French · français"),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByText("French → Spanish"),
    ).not.toBeInTheDocument();
  },
};

export const TypeFromLanguage: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const from = canvas.getByRole("combobox", { name: "From language" });
    await userEvent.type(from, "Spanish");
    await userEvent.keyboard("{Enter}");
    await expect(from).toHaveValue("Spanish");
    await expect(
      canvas.getByText("Showing 3 of 3 dictionaries, free first"),
    ).toBeVisible();
    await expect(canvas.getByText("Spanish → French")).toBeVisible();
    await userEvent.click(from);
    await userEvent.type(from, "French", { skipClick: true });
    await userEvent.keyboard("{Enter}");
    await expect(from).toHaveValue("French");
    await expect(
      canvas.getByText("Showing 3 of 3 dictionaries, free first"),
    ).toBeVisible();
    await expect(canvas.getByText("French · français")).toBeVisible();
    await expect(canvas.getByText("French → Spanish")).toBeVisible();
    await expect(canvas.getByText("Universal → French")).toBeVisible();
    await expect(
      canvas.queryByText("Spanish · español"),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByText("Spanish → French"),
    ).not.toBeInTheDocument();
  },
};

export const OnlyFromFrench: Story = {
  args: { initialTab: "available", initialFrom: "fr" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(
      canvas.getByRole("combobox", { name: "From language" }),
    ).toHaveValue("French");
    await expect(
      canvas.getByText("Showing 3 of 3 dictionaries, free first"),
    ).toBeVisible();
    await expect(canvas.getByText("French · français")).toBeVisible();
    await expect(canvas.getByText("French → Spanish")).toBeVisible();
    await expect(canvas.getByText("Universal → French")).toBeVisible();
    await expect(
      canvas.queryByText("Spanish · español"),
    ).not.toBeInTheDocument();
  },
};

export const LanguageSearch: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const input = canvas.getByRole("combobox", { name: "From language" });
    await userEvent.click(input);
    await userEvent.type(input, "Germ");
    const option = await screen.findByRole("option", { name: "German" });
    await userEvent.click(option);
    await expect(
      canvas.getByText("Showing 3 of 3 dictionaries, free first"),
    ).toBeVisible();
    await expect(input).toHaveValue("German");
  },
};

export const SourceFilterPaid: Story = {
  args: {
    initialTab: "available",
    initialSource: "readerDictPaid",
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(
      canvas.getByText("Showing 4 of 4 dictionaries, free first"),
    ).toBeVisible();
    await expect(canvas.getByText("Spanish → French")).toBeVisible();
    await expect(canvas.getByText("French → Spanish")).toBeVisible();
    await expect(canvas.getByText("Universal → French")).toBeVisible();
    await expect(canvas.getByText("German → English")).toBeVisible();
    await expect(canvas.getByText("Price not available")).toBeVisible();
    await expect(canvas.getAllByText("Bilingual").length).toBeGreaterThan(0);
    await expect(canvas.getByText("Universal")).toBeVisible();
    await expect(
      canvas.queryByText("French · français"),
    ).not.toBeInTheDocument();
  },
};

export const NeedsRestoreNotBuyable: Story = {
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
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const row = canvas
      .getByRole("button", { name: "Spanish → French" })
      .closest("tr");
    if (!row) throw new Error("Spanish → French entry is not in a row");
    await expect(within(row).getByText("Needs restoring")).toBeVisible();
    await expect(within(row).queryByText("€4.99")).not.toBeInTheDocument();
    await expect(
      within(row).queryByRole("button", { name: "Buy" }),
    ).not.toBeInTheDocument();
    await userEvent.click(within(row).getByRole("button", { name: "Restore" }));
    const dialog = await inDialog();
    await dialog.findByRole("heading", { name: "Restore a purchase" });
    await expect(args.purchasesApi.startRestore).toHaveBeenCalledWith("123456");
  },
};

export const NeedsRestoreFreeBundle: Story = {
  args: {
    initialTab: "available",
    initialSearch: "French · français",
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
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const row = canvas
      .getByRole("button", { name: "French · français" })
      .closest("tr");
    if (!row) throw new Error("French entry is not in a row");
    await expect(within(row).getByText("Free")).toBeVisible();
    await expect(
      within(row).getByRole("button", { name: "Install" }),
    ).toBeVisible();
    await expect(
      within(row).queryByRole("button", { name: "Restore" }),
    ).not.toBeInTheDocument();
    await expect(
      within(row).queryByRole("button", { name: "Buy" }),
    ).not.toBeInTheDocument();
  },
};

export const NeedsRestoreInstalled: Story = {
  args: {
    initialTab: "available",
    initialFrom: "fr",
    initialTo: "es",
    api: fixedOverviewApi(overviewWith([paidInstalled], [], healthySources)),
    purchasesApi: purchasesApiWith(
      {},
      {
        dictionaries: [{ ...purchasedFrEs, status: "needsRestore" }],
      },
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    const row = canvas
      .getByRole("button", { name: "French → Spanish" })
      .closest("tr");
    if (!row) throw new Error("French → Spanish entry is not in a row");
    await expect(within(row).getByText("Needs restoring")).toBeVisible();
    await expect(within(row).getByText("Installed")).toBeVisible();
    await expect(
      within(row).queryByRole("button", { name: "Restore" }),
    ).not.toBeInTheDocument();
    await expect(
      within(row).queryByRole("button", { name: "Buy" }),
    ).not.toBeInTheDocument();
    await expect(
      within(row).queryByRole("button", { name: "Install" }),
    ).not.toBeInTheDocument();
  },
};

export const InstalledMarker: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(canvas.getAllByText("Installed").length).toBeGreaterThan(0);
    const row = canvas
      .getByRole("button", { name: "French · français" })
      .closest("tr");
    if (!row) throw new Error("French entry is not in a row");
    await expect(
      within(row).queryByRole("button", { name: "Install" }),
    ).toBeNull();
  },
};

export const NoMatches: Story = {
  args: { initialTab: "available", initialSearch: "nowhere" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("No dictionaries match your filters");
    await expect(
      canvas.getByText("Showing 0 of 0 dictionaries, free first"),
    ).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Clear filters" }),
    );
    await expect(
      canvas.getByRole("textbox", { name: "Search dictionaries" }),
    ).toHaveValue("");
    await expect(
      canvas.getByText(
        `Showing ${PAGE_SIZE} of ${AVAILABLE_COUNT} dictionaries, free first`,
      ),
    ).toBeVisible();
  },
};

export const ShowMore: Story = {
  args: { initialTab: "available" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("tab", { name: AVAILABLE_TAB });
    await expect(
      canvas.getByText(
        `Showing ${PAGE_SIZE} of ${AVAILABLE_COUNT} dictionaries, free first`,
      ),
    ).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: `Show ${SHOW_MORE_STEP} more` }),
    );
    await expect(
      canvas.getByText(
        `Showing ${PAGE_SIZE + SHOW_MORE_STEP} of ${AVAILABLE_COUNT} dictionaries, free first`,
      ),
    ).toBeVisible();
  },
};
