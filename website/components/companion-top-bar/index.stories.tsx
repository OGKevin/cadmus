import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { fn } from "storybook/test";
import { CompanionTopBar } from "./index";

const meta: Meta<typeof CompanionTopBar> = {
  title: "Components/CompanionTopBar",
  component: CompanionTopBar,
  parameters: { layout: "fullscreen" },
  args: {
    settingsCurrent: false,
    logsCurrent: false,
    otaCurrent: false,
    version: "v0.12.0",
    onHome: fn(),
    onSettings: fn(),
    onLogs: fn(),
    onOta: fn(),
  },
};

export default meta;
type Story = StoryObj<typeof CompanionTopBar>;

export const Home: Story = {};
export const NoVersion: Story = { args: { version: "" } };
export const Settings: Story = { args: { settingsCurrent: true } };
export const Logs: Story = { args: { logsCurrent: true } };
export const Ota: Story = { args: { otaCurrent: true } };
