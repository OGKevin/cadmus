import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { Text } from "@cloudflare/kumo/components/text";
import { Panel } from "./index";

const meta: Meta<typeof Panel> = {
  title: "Components/Panel",
  component: Panel,
  args: {
    className: "flex flex-col gap-1",
    children: (
      <>
        <Text variant="secondary" size="sm">
          Model
        </Text>
        <Text>Kobo Libra 2</Text>
      </>
    ),
  },
};

export default meta;
type Story = StoryObj<typeof Panel>;

export const Default: Story = {};
