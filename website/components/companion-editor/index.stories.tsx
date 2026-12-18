import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, userEvent, within } from "storybook/test";
import { settingsFixture } from "@/components/companion-categories/fixture";
import { settle } from "@/lib/story-test";
import { CompanionEditor } from "./index";

const meta: Meta<typeof CompanionEditor> = {
  title: "Companion/Settings/Page",
  component: CompanionEditor,
  tags: ["visual"],
  parameters: { layout: "padded" },
};

export default meta;
type Story = StoryObj<typeof CompanionEditor>;

export const Settings: Story = {
  args: { settings: settingsFixture },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const general = await canvas.findByRole("tab", { name: "General" });
    expect(general).toHaveAttribute("aria-selected", "true");

    expect(canvas.getByRole("combobox", { name: "Language" })).toBeDisabled();
    expect(
      canvas.getByRole("textbox", { name: "NTP Server (hostname or IP)" }),
    ).toBeDisabled();
    expect(
      canvas.getByRole("switch", { name: "Automatic Time Sync" }),
    ).toBeDisabled();
    expect(canvas.queryByText("Could not load settings.")).toBeNull();
    expect(canvas.queryByRole("button", { name: "Try again" })).toBeNull();

    const power = canvas.getByRole("tab", { name: "Power" });
    await userEvent.click(power);
    expect(power).toHaveAttribute("aria-selected", "true");
    expect(general).toHaveAttribute("aria-selected", "false");
    const autoSuspend = await canvas.findByRole("textbox", {
      name: "Auto Suspend (minutes, 0 = never)",
    });
    expect(autoSuspend).toHaveValue("30");
    expect(autoSuspend).toBeDisabled();
    expect(
      canvas.getByRole("textbox", {
        name: "Auto Power Off (days, 0 = never)",
      }),
    ).toBeVisible();

    await userEvent.click(general);
    expect(general).toHaveAttribute("aria-selected", "true");
    expect(
      canvas.queryByRole("textbox", {
        name: "Auto Suspend (minutes, 0 = never)",
      }),
    ).toBeNull();
    await settle();
  },
};

export const Loading: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(canvas.getByText("Loading.")).toBeVisible();
    expect(canvas.queryByText("Could not load settings.")).toBeNull();
    expect(canvas.queryByRole("button", { name: "Try again" })).toBeNull();
    expect(canvas.queryByRole("combobox")).toBeNull();
  },
};
