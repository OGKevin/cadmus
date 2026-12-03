import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { GitBranchIcon } from "@phosphor-icons/react";
import { Button } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { Section } from "./index";

const meta: Meta<typeof Section> = {
  title: "Components/Section",
  component: Section,
  parameters: { layout: "padded" },
  args: {
    icon: <GitBranchIcon size={18} />,
    title: "Main branch",
    children: <Text variant="secondary">Section body</Text>,
  },
};

export default meta;
type Story = StoryObj<typeof Section>;

export const Default: Story = {};

export const WithAction: Story = {
  args: {
    action: (
      <Button size="sm" variant="ghost">
        Refresh
      </Button>
    ),
  },
};
