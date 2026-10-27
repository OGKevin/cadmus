import { Input } from "@cloudflare/kumo/components/input";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { LabeledField } from "./index";

const meta: Meta<typeof LabeledField> = {
  title: "Components/LabeledField",
  component: LabeledField,
  parameters: { layout: "centered" },
  args: {
    caption: "Library name",
    children: <Input aria-label="Library name" defaultValue="Books" />,
  },
};

export default meta;
type Story = StoryObj<typeof LabeledField>;

export const Plain: Story = {};
export const WithHelp: Story = {
  args: { help: <span>Shown in the library switcher.</span> },
};
