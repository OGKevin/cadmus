import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { settingsFixture } from "@/components/companion-categories/fixture";
import { CompanionEditor } from "./index";

const meta: Meta<typeof CompanionEditor> = {
  title: "Components/CompanionEditor",
  component: CompanionEditor,
  parameters: { layout: "padded" },
};

export default meta;
type Story = StoryObj<typeof CompanionEditor>;

export const Settings: Story = { args: { settings: settingsFixture } };
export const Loading: Story = {};
