import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { mockGetFile, mockListDirectory } from "./fixtures";
import { DirectoryBrowser, PathBrowser as PathBrowserControl } from "./index";

const meta: Meta<typeof DirectoryBrowser> = {
  title: "Components/FileBrowser",
  component: DirectoryBrowser,
  parameters: {
    nextjs: { appDirectory: false },
  },
};

export default meta;
type Story = StoryObj<typeof DirectoryBrowser>;

export const Directory: Story = {
  render: () => (
    <DirectoryBrowser
      listDirectory={mockListDirectory}
      onClose={() => undefined}
      onSelect={() => undefined}
    />
  ),
};

export const FileBrowser: Story = {
  render: () => (
    <DirectoryBrowser
      extensions={[
        "EXTENSION_PNG",
        "EXTENSION_JPG",
        "EXTENSION_JPEG",
        "EXTENSION_WEBP",
        "EXTENSION_SVG",
      ]}
      listDirectory={mockListDirectory}
      mode="file"
      onClose={() => undefined}
      onGetFile={mockGetFile}
      onSelect={() => undefined}
    />
  ),
};

export const PathBrowser: Story = {
  render: () => (
    <PathBrowserControl
      disabled={false}
      path="/mnt/onboard/books"
      onListDirectory={mockListDirectory}
      onSelect={() => undefined}
    />
  ),
};
