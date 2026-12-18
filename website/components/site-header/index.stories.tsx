import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fireEvent, userEvent, within } from "storybook/test";
import { settle } from "@/lib/story-test";
import { SiteHeader } from "./index";

const meta: Meta<typeof SiteHeader> = {
  title: "Site/Header",
  component: SiteHeader,
  tags: ["visual"],
  parameters: {
    layout: "fullscreen",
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
