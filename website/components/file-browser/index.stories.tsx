import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, screen, userEvent, waitFor, within } from "storybook/test";
import type { DirectoryListing } from "@/lib/companion";
import { inDialog, settle } from "@/lib/story-test";
import { mockGetFile, mockListDirectory } from "./fixtures";
import { DirectoryBrowser, PathBrowser as PathBrowserControl } from "./index";

const listDirectory = fn(mockListDirectory);
const onClose = fn();
const onSelect = fn();

const meta: Meta<typeof DirectoryBrowser> = {
  title: "Generic/FileBrowser",
  component: DirectoryBrowser,
  parameters: {
    nextjs: { appDirectory: false },
  },
  args: {
    listDirectory,
    onClose,
    onSelect,
  },
};

export default meta;
type Story = StoryObj<typeof DirectoryBrowser>;

export const Directory: Story = {
  play: async () => {
    onClose.mockClear();
    onSelect.mockClear();
    const dialog = await inDialog();
    expect(dialog.getByText("Choose a folder")).toBeVisible();
    const books = await dialog.findByRole("button", { name: "books" });
    expect(dialog.getByRole("button", { name: "docs" })).toBeVisible();
    expect(dialog.queryByText("cover.png")).toBeNull();
    expect(books.closest("[aria-busy]")).toHaveAttribute("aria-busy", "false");
    await userEvent.click(books);
    await dialog.findByRole("button", { name: "fiction" });
    expect(
      dialog.getByRole("navigation", { name: "/mnt/onboard / books" }),
    ).toBeVisible();
    await userEvent.click(
      dialog.getByRole("button", { name: "Select this folder" }),
    );
    expect(onSelect).toHaveBeenCalledOnce();
    expect(onSelect).toHaveBeenCalledWith("/mnt/onboard/books");
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    expect(onClose).toHaveBeenCalledOnce();
    await userEvent.click(dialog.getByRole("button", { name: "/mnt/onboard" }));
    await dialog.findByRole("button", { name: "docs" });
    await userEvent.click(dialog.getByRole("button", { name: "docs" }));
    expect(await dialog.findByText("No folders here.")).toBeVisible();
  },
};

export const FileBrowser: Story = {
  render: (args) => (
    <DirectoryBrowser
      {...args}
      extensions={[
        "EXTENSION_PNG",
        "EXTENSION_JPG",
        "EXTENSION_JPEG",
        "EXTENSION_WEBP",
        "EXTENSION_SVG",
      ]}
      mode="file"
      onGetFile={mockGetFile}
    />
  ),
  play: async () => {
    onClose.mockClear();
    onSelect.mockClear();
    const dialog = await inDialog();
    expect(dialog.getByText("Choose an image")).toBeVisible();
    const cover = await dialog.findByRole("button", { name: "cover.png" });
    await waitFor(() =>
      expect(cover.querySelector("img")?.naturalWidth).toBeGreaterThan(0),
    );
    expect(dialog.getByRole("button", { name: "books" })).toBeVisible();
    expect(dialog.getByRole("button", { name: "docs" })).toBeVisible();
    await userEvent.click(cover);
    expect(onSelect).toHaveBeenCalledOnce();
    expect(onSelect).toHaveBeenCalledWith("/mnt/onboard/cover.png");
    await userEvent.click(dialog.getByRole("button", { name: "books" }));
    await dialog.findByRole("button", { name: "fiction" });
    await userEvent.click(dialog.getByRole("button", { name: "fiction" }));
    expect(await dialog.findByText("No images here.")).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    expect(onClose).toHaveBeenCalledOnce();
  },
};

export const PathBrowser: Story = {
  tags: ["visual"],
  render: (args) => (
    <PathBrowserControl
      disabled={false}
      path="/mnt/onboard/books"
      onListDirectory={args.listDirectory}
      onSelect={args.onSelect}
    />
  ),
  play: async ({ canvasElement }) => {
    onClose.mockClear();
    onSelect.mockClear();
    listDirectory.mockClear();
    const canvas = within(canvasElement);
    expect(canvas.getByText("/mnt/onboard/books")).toBeVisible();
    const browse = canvas.getByRole("button", { name: "Browse" });
    expect(browse).toBeEnabled();

    let resolveListing: ((listing: DirectoryListing) => void) | undefined;
    listDirectory.mockImplementationOnce(() => {
      const { promise, resolve } = Promise.withResolvers<DirectoryListing>();
      resolveListing = resolve;
      return promise;
    });
    await userEvent.click(browse);
    const dialog = await inDialog();
    expect(dialog.getByText("Choose a folder")).toBeVisible();
    expect(
      dialog.getByRole("button", { name: "Select this folder" }),
    ).toBeDisabled();
    await waitFor(() => expect(resolveListing).toBeDefined());
    resolveListing!(await mockListDirectory("/mnt/onboard/books"));
    await waitFor(() =>
      expect(
        dialog.getByRole("button", { name: "Select this folder" }),
      ).toBeEnabled(),
    );
    expect(
      dialog.getByRole("navigation", { name: "/mnt/onboard / books" }),
    ).toBeVisible();
    await userEvent.click(
      dialog.getByRole("button", { name: "Select this folder" }),
    );
    expect(onSelect).toHaveBeenCalledOnce();
    expect(onSelect).toHaveBeenCalledWith("/mnt/onboard/books");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    await userEvent.click(browse);
    const reopened = await inDialog();
    await reopened.findByRole("button", { name: "fiction" });
    await userEvent.click(reopened.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(onSelect).toHaveBeenCalledOnce();
    await settle();
  },
};

export const DirectoryError: Story = {
  args: {
    listDirectory: async () => {
      throw new Error("Permission denied");
    },
  },
  play: async () => {
    onClose.mockClear();
    onSelect.mockClear();
    const dialog = await inDialog();
    expect(dialog.getByText("Could not list that folder.")).toBeVisible();
    expect(dialog.getByText("Permission denied")).toBeVisible();
    expect(
      dialog.getByRole("button", { name: "Select this folder" }),
    ).toBeDisabled();
    expect(dialog.queryByRole("button", { name: "books" })).toBeNull();
  },
};
