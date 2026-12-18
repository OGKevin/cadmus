import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, userEvent, within } from "storybook/test";
import { SavedInput } from "./index";

const meta: Meta<typeof SavedInput> = {
  title: "Generic/SavedInput",
  component: SavedInput,
  parameters: { layout: "centered" },
  args: {
    "aria-label": "Device name",
    className: "w-64",
    defaultValue: "Cadmus",
    savedLabel: "Saved",
    tick: 0,
  },
};

export default meta;
type Story = StoryObj<typeof SavedInput>;

export const Idle: Story = {
  tags: ["visual"],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", { name: "Device name" });
    await expect(input).toHaveValue("Cadmus");
    await expect(canvas.queryByText("Saved")).toBeNull();
    await expect(canvasElement.querySelector(".companion-saved")).toBeNull();
  },
};

export const JustSaved: Story = {
  args: { tick: 1 },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByRole("textbox", { name: "Device name" }),
    ).toHaveValue("Cadmus");
    await expect(canvas.getByText("Saved")).toBeInTheDocument();
    await expect(
      canvasElement.querySelector(".companion-saved"),
    ).not.toBeNull();
  },
};

export const Disabled: Story = {
  tags: ["visual"],
  args: { disabled: true },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", { name: "Device name" });
    await expect(input).toBeDisabled();
    await expect(input).toHaveValue("Cadmus");
    await userEvent.click(input);
    await userEvent.keyboard("X");
    await expect(input).toHaveValue("Cadmus");
    await expect(canvas.queryByText("Saved")).toBeNull();
  },
};
