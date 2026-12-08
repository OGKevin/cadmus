import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { settingsFixture } from "@/components/companion-categories/fixture";
import { CompanionPage } from "./companion";

const meta: Meta<typeof CompanionPage> = {
  title: "Pages/Companion",
  component: CompanionPage,
  parameters: { layout: "fullscreen", pageChrome: true, siteHeader: false },
};

export default meta;
type Story = StoryObj<typeof CompanionPage>;

export const Instructions: Story = {};

export const Home: Story = {
  args: {
    token: "123456",
    status: {
      version: "v0.12.0",
      hostname: "cadmus-01a15843796a7710ada3dcc67bba96aa",
      locale: "en",
    },
  },
};

export const Editor: Story = {
  args: { settings: settingsFixture, view: "settings" },
};
