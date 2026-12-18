import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, screen, userEvent, waitFor, within } from "storybook/test";
import { inDialog, replaceText, settle } from "@/lib/story-test";
import { SettingsSections } from "./index";
import { IntermissionsPage, LibrariesPage, ReaderPage } from "./reading";
import { mockListDirectory, settingsFixture } from "./fixture";

/**
 * Read-only props: without a live device token the editor disables every
 * control, so the stories render the fixture without issuing RPCs.
 */
const meta: Meta<typeof SettingsSections> = {
  title: "Companion/Settings/Categories",
  component: SettingsSections,
  tags: ["visual"],
  parameters: { layout: "padded" },
  args: {
    settings: settingsFixture,
    busy: () => true,
    onPatch: fn(),
    onRequest: fn(),
    onListDirectory: mockListDirectory,
  },
};

export default meta;
type Story = StoryObj<typeof SettingsSections>;

export const AllPages: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const general = canvas.getByRole("tab", { name: "General" });
    expect(general).toHaveAttribute("aria-selected", "true");
    expect(canvas.getByText("Language")).toBeVisible();
    expect(canvas.getByRole("combobox", { name: "Language" })).toBeDisabled();
    expect(
      canvas.getByRole("textbox", { name: "NTP Server (hostname or IP)" }),
    ).toBeDisabled();
    expect(
      canvas.getByRole("switch", { name: "Automatic Time Sync" }),
    ).toBeDisabled();

    const power = canvas.getByRole("tab", { name: "Power" });
    await userEvent.click(power);
    expect(power).toHaveAttribute("aria-selected", "true");
    expect(general).toHaveAttribute("aria-selected", "false");
    expect(
      await canvas.findByRole("textbox", {
        name: "Auto Suspend (minutes, 0 = never)",
      }),
    ).toBeDisabled();
    expect(
      canvas.getByRole("textbox", {
        name: "Auto Power Off (days, 0 = never)",
      }),
    ).toBeVisible();

    const reader = canvas.getByRole("tab", { name: "Reader" });
    await userEvent.click(reader);
    expect(reader).toHaveAttribute("aria-selected", "true");
    expect(
      await canvas.findByRole("combobox", { name: "Font Family" }),
    ).toBeDisabled();
    expect(canvas.getByText("Dithered File Types")).toBeVisible();

    const libraries = canvas.getByRole("tab", { name: "Libraries" });
    await userEvent.click(libraries);
    expect(libraries).toHaveAttribute("aria-selected", "true");
    expect(
      await canvas.findByRole("textbox", { name: "Name of Books" }),
    ).toBeDisabled();
    expect(canvas.getByRole("button", { name: "Add library" })).toBeDisabled();

    const intermissions = canvas.getByRole("tab", { name: "Intermissions" });
    await userEvent.click(intermissions);
    expect(intermissions).toHaveAttribute("aria-selected", "true");
    expect(
      await canvas.findByRole("combobox", { name: "Suspend Screen" }),
    ).toHaveTextContent("Logo");
    expect(canvas.getByText("Could not load this image.")).toBeVisible();

    const telemetry = canvas.getByRole("tab", { name: "Telemetry" });
    await userEvent.click(telemetry);
    expect(telemetry).toHaveAttribute("aria-selected", "true");
    const logging = await canvas.findByRole("switch", {
      name: "Enable Logging",
    });
    expect(logging).toBeChecked();
    expect(logging).toBeDisabled();
    expect(canvas.getByRole("combobox", { name: "Log Level" })).toBeDisabled();

    const importTab = canvas.getByRole("tab", { name: "Import" });
    await userEvent.click(importTab);
    expect(importTab).toHaveAttribute("aria-selected", "true");
    const syncMetadata = await canvas.findByRole("switch", {
      name: "Sync Metadata",
    });
    expect(syncMetadata).toBeChecked();
    expect(syncMetadata).toBeDisabled();
    const epubSwitches = canvas.getAllByRole("switch", { name: "EPUB" });
    expect(epubSwitches).toHaveLength(2);
    for (const epub of epubSwitches) {
      expect(epub).toBeChecked();
      expect(epub).toBeDisabled();
    }
    expect(canvas.queryByText("Could not load settings.")).toBeNull();

    await userEvent.click(general);
    expect(general).toHaveAttribute("aria-selected", "true");
    await settle();
  },
};

export const Reader: Story = {
  render: (args) => <ReaderPage {...args} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const font = canvas.getByRole("combobox", { name: "Font Family" });
    expect(font).toHaveTextContent("Libertinus Serif");
    expect(font).toBeDisabled();
    const endOfBook = canvas.getByRole("combobox", {
      name: "End of Book Action",
    });
    expect(endOfBook).toHaveTextContent("Notify");
    expect(endOfBook).toBeDisabled();

    const png = canvas.getByRole("switch", { name: "PNG" });
    expect(png).toBeChecked();
    expect(png).toBeDisabled();
    expect(canvas.getByRole("switch", { name: "EPUB" })).not.toBeChecked();
    expect(canvas.getByRole("switch", { name: "PDF" })).not.toBeChecked();

    const regular = canvas.getByRole("textbox", {
      name: "Regular refresh rate (0 = never)",
    });
    expect(regular).toHaveValue("50");
    expect(regular).toBeDisabled();
    expect(
      canvas.getByRole("textbox", {
        name: "Inverted refresh rate (0 = never)",
      }),
    ).toHaveValue("10");

    const pdfRegular = canvas.getByRole("textbox", {
      name: "PDF regular refresh rate (0 = never)",
    });
    expect(pdfRegular).toHaveValue("40");
    expect(pdfRegular).toBeDisabled();
    expect(
      canvas.getByRole("textbox", {
        name: "PDF inverted refresh rate (0 = never)",
      }),
    ).toHaveValue("20");
    expect(
      canvas.getByRole("button", {
        name: "Remove the PDF refresh rate override",
      }),
    ).toBeDisabled();
    expect(
      canvas.getByRole("combobox", { name: "Add file type" }),
    ).toBeDisabled();
    expect(canvas.queryByText("Could not load settings.")).toBeNull();
    await settle();
  },
};

export const Libraries: Story = {
  render: (args) => <LibrariesPage {...args} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const name = canvas.getByRole("textbox", { name: "Name of Books" });
    expect(name).toHaveValue("Books");
    expect(name).toBeDisabled();
    expect(canvas.getByText("/mnt/onboard/books")).toBeVisible();
    expect(
      canvas.getByRole("button", { name: "Browse for Books" }),
    ).toBeDisabled();

    const finished = canvas.getByRole("combobox", {
      name: "Finished action for Books",
    });
    expect(finished).toHaveTextContent("Default (inherit)");
    expect(finished).toBeDisabled();

    const remove = canvas.getByRole("button", { name: "Remove Books" });
    expect(remove).toHaveAttribute("aria-disabled", "true");
    expect(remove.textContent).toContain(
      "Selected and only libraries cannot be removed",
    );
    expect(canvas.getByRole("button", { name: "Add library" })).toBeDisabled();
    expect(canvas.queryByText("Could not load settings.")).toBeNull();
    await settle();
  },
};

export const Intermissions: Story = {
  render: (args) => <IntermissionsPage {...args} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const suspend = canvas.getByRole("combobox", { name: "Suspend Screen" });
    expect(suspend).toHaveTextContent("Logo");
    expect(suspend).toBeDisabled();
    const powerOff = canvas.getByRole("combobox", {
      name: "Power Off Screen",
    });
    expect(powerOff).toHaveTextContent("Cover");
    expect(powerOff).toBeDisabled();
    const share = canvas.getByRole("combobox", { name: "Share Screen" });
    expect(share).toHaveTextContent("/mnt/onboard/.adds/cadmus/share.png");
    expect(share).toBeDisabled();

    expect(canvas.getByText("Could not load this image.")).toBeVisible();
    const fill = canvas.getByLabelText("Fill Color") as HTMLInputElement;
    expect(fill.value).toBe("#ffffff");
    expect(fill).toBeDisabled();
    const chooseImage = canvas.getAllByRole("button", {
      name: "Choose image",
    });
    expect(chooseImage).toHaveLength(3);
    for (const button of chooseImage) {
      expect(button).toBeDisabled();
    }
    expect(canvas.queryByText("Could not load settings.")).toBeNull();
    await settle();
  },
};

export const Editable: Story = {
  args: {
    busy: () => false,
    onPatch: fn(),
    onRequest: fn(),
  },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const autoTime = canvas.getByRole("switch", {
      name: "Automatic Time Sync",
    });
    expect(autoTime).toBeChecked();
    expect(autoTime).toBeEnabled();
    await userEvent.click(autoTime);
    expect(args.onPatch).toHaveBeenCalledTimes(1);
    expect(args.onPatch).toHaveBeenCalledWith("general.autoTime", {
      general: { autoTime: false },
    });

    const ntp = canvas.getByRole("textbox", {
      name: "NTP Server (hostname or IP)",
    });
    expect(ntp).toBeEnabled();
    await replaceText(ntp, "time.example.org");
    await userEvent.tab();
    await waitFor(() =>
      expect(args.onPatch).toHaveBeenCalledWith("general.ntpServer", {
        general: { ntpServer: "time.example.org" },
      }),
    );
    expect(args.onPatch).toHaveBeenCalledTimes(2);

    const libraries = canvas.getByRole("tab", { name: "Libraries" });
    await userEvent.click(libraries);
    expect(libraries).toHaveAttribute("aria-selected", "true");
    const add = await canvas.findByRole("button", { name: "Add library" });
    expect(add).toBeEnabled();
    await userEvent.click(add);
    const dialog = await inDialog();
    expect(dialog.getByText("Choose a folder")).toBeVisible();
    await userEvent.click(await dialog.findByRole("button", { name: "books" }));
    await waitFor(() =>
      expect(dialog.getByText("No folders here.")).toBeVisible(),
    );
    const select = dialog.getByRole("button", { name: "Select this folder" });
    await waitFor(() => expect(select).toBeEnabled());
    await userEvent.click(select);
    expect(args.onRequest).toHaveBeenCalledTimes(1);
    expect(args.onRequest).toHaveBeenCalledWith(
      "libraries",
      expect.any(Function),
    );
    expect(screen.queryByRole("dialog")).toBeNull();

    const reader = canvas.getByRole("tab", { name: "Reader" });
    await userEvent.click(reader);
    expect(reader).toHaveAttribute("aria-selected", "true");
    const pdfRegular = await canvas.findByRole("textbox", {
      name: "PDF regular refresh rate (0 = never)",
    });
    expect(pdfRegular).toBeEnabled();
    expect(pdfRegular).toHaveValue("40");
    await replaceText(pdfRegular, "30");
    await userEvent.tab();
    await waitFor(() =>
      expect(args.onRequest).toHaveBeenCalledWith(
        "reader.refreshRateOverrides",
        expect.any(Function),
      ),
    );
    expect(args.onRequest).toHaveBeenCalledTimes(2);
    expect(args.onPatch).toHaveBeenCalledTimes(2);
    await settle();
  },
};
