import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { SavedInput } from "./index";

const meta: Meta<typeof SavedInput> = {
  title: "Components/SavedInput",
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

export const Idle: Story = {};
export const JustSaved: Story = { args: { tick: 1 } };
export const Disabled: Story = { args: { disabled: true } };
