import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, within } from "storybook/test";
import { DocCard } from "./index";
import { BookOpenIcon } from "@phosphor-icons/react";

const meta: Meta<typeof DocCard> = {
  title: "Home/DocCard",
  component: DocCard,
  tags: ["visual"],
  parameters: {
    layout: "centered",
  },
  args: {
    label: "User Guide",
    description: "Installation, configuration, and usage",
    href: "/guide/",
    icon: BookOpenIcon,
  },
};

export default meta;

type Story = StoryObj<typeof DocCard>;

export const UserGuide: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const link = canvas.getByRole("link", { name: /User Guide/ });
    await expect(link).toBeVisible();
    await expect(link).toHaveTextContent(
      "Installation, configuration, and usage",
    );
    await expect(link).toHaveAttribute("href", "/guide/");
  },
};
