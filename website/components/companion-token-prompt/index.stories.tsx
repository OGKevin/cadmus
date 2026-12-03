import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { fn } from "storybook/test";
import { TokenPrompt } from "./index";

const meta: Meta<typeof TokenPrompt> = {
  title: "Components/CompanionTokenPrompt",
  component: TokenPrompt,
  parameters: { layout: "centered" },
  args: { onToken: fn() },
};

export default meta;
type Story = StoryObj<typeof TokenPrompt>;

export const Default: Story = {};
export const Invalid: Story = { args: { invalid: true } };
