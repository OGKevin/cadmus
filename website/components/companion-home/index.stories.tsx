import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { fn } from "storybook/test";
import { CompanionHome } from "./index";

const meta: Meta<typeof CompanionHome> = {
  title: "Components/CompanionHome",
  component: CompanionHome,
  parameters: { layout: "padded" },
  args: {
    status: {
      version: "v0.12.0",
      hostname: "cadmus-01a15843796a7710ada3dcc67bba96aa",
      locale: "en",
    },
    onSettings: fn(),
    onLogs: fn(),
    onOta: fn(),
  },
};

export default meta;
type Story = StoryObj<typeof CompanionHome>;

export const WithStatus: Story = {};
