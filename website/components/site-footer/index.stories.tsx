import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, within } from "storybook/test";
import { SiteFooter } from "./index";

const meta: Meta<typeof SiteFooter> = {
  title: "Site/Footer",
  component: SiteFooter,
  parameters: {
    layout: "fullscreen",
  },
};

export default meta;

type Story = StoryObj<typeof SiteFooter>;

export const Default: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const year = new Date().getFullYear();
    const footer = canvas.getByRole("contentinfo");
    expect(footer.textContent?.replace(/\s+/g, " ")).toContain(
      `${year} Cadmus — powered by Next.js, mdBook, kumo and storybook.`,
    );

    const links = [
      ["Next.js", "https://nextjs.org/"],
      ["mdBook", "https://rust-lang.github.io/mdBook/"],
      ["kumo", "https://github.com/cloudflare/kumo"],
      ["storybook.", "https://github.com/storybookjs/storybook"],
    ] as const;

    for (const [name, href] of links) {
      const link = canvas.getByRole("link", { name });
      expect(link).toHaveAttribute("href", href);
      expect(link).toHaveAttribute("target", "_blank");
      expect(link).toHaveAttribute("rel", "noopener noreferrer");
    }
  },
};
