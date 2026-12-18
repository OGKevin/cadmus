import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, within } from "storybook/test";
import { NotFoundPage } from "./not-found";

const meta: Meta<typeof NotFoundPage> = {
  title: "Site/NotFound",
  component: NotFoundPage,
  tags: ["visual"],
  parameters: { layout: "fullscreen", pageChrome: true },
};

export default meta;
type Story = StoryObj<typeof NotFoundPage>;

export const NotFound: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(
      canvas.getByRole("heading", { level: 1, name: "404" }),
    ).toBeVisible();
    expect(canvas.getByText("Page not found.")).toBeVisible();
    const home = canvas.getByRole("link", { name: "Back to home" });
    expect(home).toHaveAttribute("href", "/en/");
    expect(
      canvas.getByRole("button", { name: "Change language" }),
    ).toBeVisible();
  },
};
