import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, within } from "storybook/test";
import { Badge } from "./index";

const meta: Meta<typeof Badge> = {
  title: "Generic/Badge",
  component: Badge,
  tags: ["visual"],
  parameters: { layout: "centered" },
  args: { children: "Label" },
};

export default meta;
type Story = StoryObj<typeof Badge>;

export const Secondary: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Label")).toBeVisible();
  },
};

export const Beta: Story = {
  args: { variant: "beta", children: "Beta" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Beta")).toBeVisible();
  },
};

export const Success: Story = {
  args: { variant: "success", children: "Stable" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Stable")).toBeVisible();
  },
};

export const Error: Story = {
  args: { variant: "error", children: "Deprecated" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Deprecated")).toBeVisible();
  },
};

export const Info: Story = {
  args: { variant: "info", children: "Preview" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Preview")).toBeVisible();
  },
};

export const Warning: Story = {
  args: { variant: "warning", children: "Experimental" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Experimental")).toBeVisible();
  },
};
