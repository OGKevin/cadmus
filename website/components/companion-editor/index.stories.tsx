import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { categoriesFixture } from "@/components/pages/companion.fixtures";
import { CompanionEditor } from "./index";

const meta: Meta<typeof CompanionEditor> = {
  title: "Components/CompanionEditor",
  component: CompanionEditor,
  parameters: { layout: "padded" },
};

export default meta;
type Story = StoryObj<typeof CompanionEditor>;

export const Categories: Story = { args: { categories: categoriesFixture } };
export const Loading: Story = {};
