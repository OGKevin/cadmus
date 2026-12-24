import { RootProvider } from "fumadocs-ui/provider/next";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fireEvent, userEvent, waitFor, within } from "storybook/test";
import { settle } from "@/lib/story-test";
import { SiteHeader } from "./index";

const meta: Meta<typeof SiteHeader> = {
  title: "Site/Header",
  component: SiteHeader,
  tags: ["visual"],
  decorators: [
    (Story) => (
      <RootProvider
        search={{ enabled: false }}
        theme={{
          hotKey: false,
          attribute: ["class", "data-mode"],
          defaultTheme: "system",
          enableSystem: true,
        }}
      >
        <Story />
      </RootProvider>
    ),
  ],
  parameters: {
    layout: "fullscreen",
    pageChrome: true,
    siteHeader: false,
    nextjs: {
      appDirectory: true,
      navigation: {
        pathname: "/",
      },
    },
  },
};

export default meta;

type Story = StoryObj<typeof SiteHeader>;

export const Default: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    localStorage.removeItem("cadmus-locale");

    const switcher = canvas.getByRole("button", {
      name: "Menu",
    });
    expect(switcher).toBeVisible();
    expect(canvas.getByRole("button", { name: "Search docs" })).toBeVisible();
    const themeGroup = canvas.getByRole("group", { name: "Change theme" });
    expect(themeGroup).toBeVisible();

    await userEvent.click(switcher);
    await waitFor(() =>
      expect(within(document.body).getByRole("menu")).toBeVisible(),
    );
    const areaMenu = within(document.body);
    expect(areaMenu.queryByRole("menuitem", { name: "Home" })).toBeNull();
    for (const name of ["Docs", "API explorer", "Rust API"]) {
      expect(areaMenu.getByRole("menuitem", { name })).not.toHaveAttribute(
        "aria-current",
      );
    }
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );

    const system = within(themeGroup).getByRole("button", { name: "System" });
    await userEvent.click(system);
    expect(localStorage.getItem("theme")).toBe("system");
    const dark = within(themeGroup).getByRole("button", { name: "Dark" });
    await userEvent.click(dark);
    expect(dark).toHaveAttribute("aria-pressed", "true");
    expect(localStorage.getItem("theme")).toBe("dark");
    await waitFor(() =>
      expect(document.documentElement).toHaveAttribute("data-mode", "dark"),
    );
    await userEvent.click(system);
    expect(system).toHaveAttribute("aria-pressed", "true");
    localStorage.removeItem("theme");

    const trigger = canvas.getByRole("button", { name: "Change language" });
    expect(trigger).toHaveTextContent("EN");
    expect(trigger).toHaveAttribute("aria-expanded", "false");

    await userEvent.click(trigger);
    expect(trigger).toHaveAttribute("aria-expanded", "true");
    const menu = canvas.getByRole("menu", { name: "Change language" });
    const english = within(menu).getByRole("menuitem", { name: "English" });
    const french = within(menu).getByRole("menuitem", { name: "French" });
    expect(english).toHaveAttribute("aria-current", "true");
    expect(french).not.toHaveAttribute("aria-current");

    await userEvent.keyboard("{Escape}");
    expect(canvas.queryByRole("menu")).toBeNull();
    expect(trigger).toHaveFocus();

    await userEvent.click(trigger);
    await fireEvent.mouseDown(document.body);
    expect(canvas.queryByRole("menu")).toBeNull();

    await userEvent.click(trigger);
    await userEvent.click(
      within(canvas.getByRole("menu")).getByRole("menuitem", {
        name: "French",
      }),
    );
    expect(localStorage.getItem("cadmus-locale")).toBe("fr");
    expect(canvas.queryByRole("menu")).toBeNull();

    localStorage.removeItem("cadmus-locale");
    await settle();
  },
};
