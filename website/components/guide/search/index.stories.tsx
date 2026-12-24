import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import { inDialog, replaceText } from "@/lib/story-test";
import type { DocsSearchIndex } from "@/lib/search/types";
import { GuideSearch, type GuideSearchProps } from "./index";

const fixture: DocsSearchIndex = {
  version: 1,
  pages: [
    {
      id: "en:/en/guide/",
      locale: "en",
      section: "Overview",
      title: "Cadmus",
      url: "/en/guide/",
      content: "Cadmus is a document reader.",
      sections: [
        {
          title: "Documentation",
          anchor: "documentation",
          content: "The Cadmus documentation site.",
        },
      ],
    },
    {
      id: "en:/en/guide/settings/",
      locale: "en",
      section: "User guide",
      title: "Settings",
      url: "/en/guide/settings/",
      content: "Cadmus settings.",
      sections: [{ title: "Fonts", anchor: "fonts", content: "Cadmus fonts." }],
    },
    {
      id: "en:/en/guide/reader/",
      locale: "en",
      section: "User guide",
      title: "Reader",
      url: "/en/guide/reader/",
      content: "Cadmus reader.",
      sections: [
        {
          title: "Reflowable books",
          anchor: "reflowable-books",
          content: "Cadmus reflowable books.",
        },
      ],
    },
    {
      id: "en:/en/guide/changelog/",
      locale: "en",
      section: "User guide",
      title: "Changelog",
      url: "/en/guide/changelog/",
      content: "Cadmus releases.",
      sections: [
        {
          title: "0.13.0 (2026-12-21)",
          anchor: "release-v0.13.0",
          content: "Cadmus rotation menu changes.",
        },
      ],
    },
    {
      id: "fr:/fr/guide/",
      locale: "fr",
      section: "Overview",
      title: "Cadmus",
      url: "/fr/guide/",
      content: "Cadmus est un lecteur de documents.",
      sections: [
        {
          title: "Documentation",
          anchor: "documentation",
          content: "Le site de documentation Cadmus.",
        },
      ],
    },
  ],
};

const loadIndex = fn(async () => fixture);
const onNavigate = fn();

const withPhone: Decorator = (Story) => (
  <div className="mx-auto max-w-[400px] rounded-[2.5rem] border-8 border-kumo-fill p-4">
    <Story />
  </div>
);

type Args = GuideSearchProps & { frame?: "phone" | "desktop" };

const meta: Meta<Args> = {
  title: "Generic/GuideSearch",
  component: GuideSearch,
  argTypes: {
    frame: { control: "inline-radio", options: ["phone", "desktop"] },
  },
  args: {
    locale: "en",
    frame: "desktop",
    loadIndex,
    onNavigate,
  },
  render: ({ frame: _frame, ...props }) => (
    <GuideSearch key={_frame} {...props} />
  ),
};

export default meta;
type Story = StoryObj<Args>;

export const Icon: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = canvas.getByRole("button", { name: "Search docs" });
    await userEvent.click(trigger);
    const dialog = await inDialog();
    const input = await dialog.findByRole("textbox", {
      name: "Search documentation",
    });
    await waitFor(async () => {
      await expect(input).toBeVisible();
    });
    await waitFor(async () => {
      await expect(
        dialog.getByText(/Type to search the whole guide/),
      ).toBeVisible();
    });
  },
};

export const KeyboardNavigation: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Search docs" }));
    const dialog = await inDialog();
    await replaceText(
      dialog.getByRole("textbox", { name: "Search documentation" }),
      "cadmus",
    );

    const options = await dialog.findAllByRole("option");
    await expect(options.length).toBeGreaterThan(2);
    await expect(options[0]).toHaveAttribute("aria-selected", "true");

    await userEvent.keyboard("{ArrowDown}");
    await expect(options[1]).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowDown}");
    await expect(options[2]).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowUp}");
    await expect(options[1]).toHaveAttribute("aria-selected", "true");

    const selected = document.querySelector<HTMLAnchorElement>(
      '[data-guide-search-hit][data-active="true"]',
    );
    const url = selected?.getAttribute("href");
    await expect(url).toBeTruthy();
    onNavigate.mockClear();
    await userEvent.keyboard("{Enter}");
    await expect(onNavigate).toHaveBeenCalledWith(url);
  },
};

export const Shortcut: Story = {
  play: async () => {
    await userEvent.keyboard("{Control>}k{/Control}");
    const dialog = await inDialog();
    const input = await dialog.findByRole("textbox", {
      name: "Search documentation",
    });
    await waitFor(async () => {
      await expect(input).toBeVisible();
    });
  },
};

export const EscapeReturnsFocus: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = canvas.getByRole("button", { name: "Search docs" });
    await userEvent.click(trigger);
    await inDialog();
    await userEvent.keyboard("{Escape}");
    await waitFor(async () => {
      await expect(within(document.body).queryByRole("dialog")).toBeNull();
    });
    await expect(trigger).toHaveFocus();
  },
};

export const PhoneIcon: Story = {
  args: { frame: "phone" },
  decorators: [withPhone],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Search docs" }));
    await inDialog();
  },
};

export const LoadFailure: Story = {
  args: (() => {
    let calls = 0;
    const failOnce = fn(async () => {
      calls += 1;
      if (calls === 1) throw new Error("device went away");
      return fixture;
    });
    return { loadIndex: failOnce };
  })(),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Search docs" }));
    const dialog = await inDialog();
    const input = dialog.getByRole("textbox", { name: "Search documentation" });
    await replaceText(input, "cadmus");
    const alert = await dialog.findByRole("alert");
    await expect(alert).toHaveTextContent(/Search is unavailable right now/);
    await userEvent.click(
      within(alert).getByRole("button", { name: "Try again" }),
    );
    await expect(await dialog.findAllByRole("option")).not.toHaveLength(0);
  },
};

export const LocalIndexRequest: Story = {
  args: { loadIndex: undefined },
  play: async ({ canvasElement }) => {
    const originalFetch = globalThis.fetch;
    const requests: string[] = [];
    globalThis.fetch = (async (input: RequestInfo | URL) => {
      requests.push(String(input));
      return new Response(JSON.stringify(fixture), {
        headers: { "content-type": "application/json" },
        status: 200,
      });
    }) as typeof fetch;

    try {
      const canvas = within(canvasElement);
      const trigger = canvas.getByRole("button", { name: "Search docs" });
      await userEvent.click(trigger);
      let dialog = await inDialog();
      await replaceText(
        dialog.getByRole("textbox", { name: "Search documentation" }),
        "cadmus",
      );
      await expect(await dialog.findAllByRole("option")).not.toHaveLength(0);
      await userEvent.keyboard("{Escape}");
      await waitFor(async () => {
        await expect(within(document.body).queryByRole("dialog")).toBeNull();
      });

      await userEvent.click(trigger);
      dialog = await inDialog();
      await replaceText(
        dialog.getByRole("textbox", { name: "Search documentation" }),
        "font",
      );
      await expect(await dialog.findAllByRole("option")).not.toHaveLength(0);
      await expect(requests).toEqual(["/_shared/docs-search.json"]);
    } finally {
      globalThis.fetch = originalFetch;
    }
  },
};

export const SingleDialogWithTwoTriggers: Story = {
  args: { loadIndex, onNavigate },
  render: () => (
    <>
      <GuideSearch loadIndex={loadIndex} locale="en" onNavigate={onNavigate} />
      <GuideSearch loadIndex={loadIndex} locale="en" onNavigate={onNavigate} />
    </>
  ),
  play: async ({ canvasElement }) => {
    await userEvent.keyboard("{Control>}k{/Control}");
    await waitFor(async () => {
      await expect(within(document.body).getAllByRole("dialog")).toHaveLength(
        1,
      );
    });
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(within(document.body).queryByRole("dialog")).toBeNull(),
    );

    const triggers = within(canvasElement).getAllByRole("button", {
      name: "Search docs",
    });
    expect(triggers).toHaveLength(2);

    const checkNoStacking = async (trigger: HTMLElement) => {
      await userEvent.click(trigger);
      await waitFor(() =>
        expect(within(document.body).getAllByRole("dialog")).toHaveLength(1),
      );
      await userEvent.keyboard("{Control>}k{/Control}");
      await waitFor(() =>
        expect(within(document.body).getAllByRole("dialog")).toHaveLength(1),
      );
      await userEvent.keyboard("{Escape}");
      await waitFor(() =>
        expect(within(document.body).queryByRole("dialog")).toBeNull(),
      );
      await userEvent.keyboard("{Control>}k{/Control}");
      await waitFor(() =>
        expect(within(document.body).getAllByRole("dialog")).toHaveLength(1),
      );
      await userEvent.keyboard("{Escape}");
      await waitFor(() =>
        expect(within(document.body).queryByRole("dialog")).toBeNull(),
      );
    };

    await checkNoStacking(triggers[0]);
    await checkNoStacking(triggers[1]);
  },
};
