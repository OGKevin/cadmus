import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, within } from "storybook/test";
import { DocGrid } from "./index";

const meta: Meta<typeof DocGrid> = {
  title: "Home/DocGrid",
  component: DocGrid,
  tags: ["visual"],
  parameters: {
    layout: "centered",
  },
};

export default meta;

type Story = StoryObj<typeof DocGrid>;

const links = [
  {
    name: /User Guide/,
    href: "/en/guide/",
  },
  {
    name: /Translations/,
    href: "https://crowdin.com/project/cadmus",
  },
  {
    name: /API Explorer/,
    href: "/en/api-explorer/",
  },
  {
    name: /Rust API/,
    href: "/en/api/cadmus_core/",
  },
  {
    name: /Browser Component Library/,
    href: "/en/storybook/",
  },
  {
    name: /Planning/,
    href: "https://github.com/users/OGKevin/projects/5/views/4",
  },
];

export const Default: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    for (const link of links) {
      const element = canvas.getByRole("link", { name: link.name });
      await expect(element).toBeVisible();
      await expect(element).toHaveAttribute("href", link.href);
    }
    await expect(canvas.getAllByRole("link")).toHaveLength(links.length);
  },
};
