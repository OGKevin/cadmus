import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, screen, userEvent, waitFor, within } from "storybook/test";
import { settle } from "@/lib/story-test";
import { LanguageSwitcher } from "./index";

const meta: Meta<typeof LanguageSwitcher> = {
  title: "Generic/LanguageSwitcher",
  component: LanguageSwitcher,
  tags: ["visual"],
  parameters: {
    layout: "centered",
    nextjs: {
      appDirectory: true,
      navigation: {
        pathname: "/",
      },
    },
  },
};

export default meta;

type Story = StoryObj<typeof LanguageSwitcher>;

export const Default: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const previous = window.localStorage.getItem("cadmus-locale");
    try {
      const trigger = canvas.getByRole("button", { name: "Change language" });
      await expect(trigger).toHaveAttribute("aria-expanded", "false");
      await expect(trigger).toHaveTextContent("EN");

      await userEvent.click(trigger);
      await expect(trigger).toHaveAttribute("aria-expanded", "true");
      const menu = await screen.findByRole("menu", {
        name: "Change language",
      });
      const english = within(menu).getByRole("menuitem", { name: "English" });
      const french = within(menu).getByRole("menuitem", { name: "French" });
      await expect(english).toHaveAttribute("aria-current", "true");
      await expect(french).not.toHaveAttribute("aria-current");

      await userEvent.click(french);
      await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
      await expect(trigger).toHaveAttribute("aria-expanded", "false");
      await expect(window.localStorage.getItem("cadmus-locale")).toBe("fr");

      await userEvent.click(trigger);
      await screen.findByRole("menu", { name: "Change language" });
      await userEvent.keyboard("{Escape}");
      await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
      await expect(trigger).toHaveFocus();

      await userEvent.click(trigger);
      await screen.findByRole("menu", { name: "Change language" });
      await userEvent.click(canvasElement);
      await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
      await settle();
    } finally {
      if (previous === null) {
        window.localStorage.removeItem("cadmus-locale");
      } else {
        window.localStorage.setItem("cadmus-locale", previous);
      }
    }
  },
};

export const French: Story = {
  globals: { locale: "fr" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = canvas.getByRole("button", { name: "Changer la langue" });
    await expect(trigger).toHaveTextContent("FR");
    await userEvent.click(trigger);
    const menu = await screen.findByRole("menu", {
      name: "Changer la langue",
    });
    await expect(
      within(menu).getByRole("menuitem", { name: "French" }),
    ).toHaveAttribute("aria-current", "true");
    await expect(
      within(menu).getByRole("menuitem", { name: "English" }),
    ).not.toHaveAttribute("aria-current");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
    await settle();
  },
};
