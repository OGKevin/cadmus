import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { SettingsSections } from "./index";
import { IntermissionsPage, LibrariesPage, ReaderPage } from "./reading";
import { mockListDirectory, settingsFixture } from "./fixture";

/**
 * Read-only props: without a live device token the editor disables every
 * control, so the stories render the fixture without issuing RPCs.
 */
const meta: Meta<typeof SettingsSections> = {
  title: "Components/CompanionSettings",
  component: SettingsSections,
  parameters: { layout: "padded" },
  args: {
    settings: settingsFixture,
    busy: () => true,
    onPatch: () => undefined,
    onRequest: () => undefined,
    onListDirectory: mockListDirectory,
  },
};

export default meta;
type Story = StoryObj<typeof SettingsSections>;

export const AllPages: Story = {};

export const Reader: Story = {
  render: (args) => <ReaderPage {...args} />,
};

export const Libraries: Story = {
  render: (args) => <LibrariesPage {...args} />,
};

export const Intermissions: Story = {
  render: (args) => <IntermissionsPage {...args} />,
};
