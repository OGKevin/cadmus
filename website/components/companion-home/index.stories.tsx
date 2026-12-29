import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, mocked, userEvent, within } from "storybook/test";
import { settle } from "@/lib/story-test";
import { CompanionHome } from "./index";

const meta: Meta<typeof CompanionHome> = {
  title: "Companion/Home/Page",
  component: CompanionHome,
  parameters: { layout: "padded" },
  tags: ["visual"],
  args: {
    status: {
      version: "v0.12.0",
      hostname: "cadmus-01a15843796a7710ada3dcc67bba96aa",
      locale: "en",
    },
    onSettings: fn(),
    onLogs: fn(),
    onOta: fn(),
    onDictionaries: fn(),
  },
};

export default meta;
type Story = StoryObj<typeof CompanionHome>;

export const WithStatus: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    mocked(args.onSettings).mockClear();
    mocked(args.onLogs).mockClear();
    mocked(args.onOta).mockClear();
    mocked(args.onDictionaries).mockClear();

    await expect(canvas.getByText("Device name")).toBeVisible();
    await expect(
      canvas.getByText("cadmus-01a15843796a7710ada3dcc67bba96aa"),
    ).toBeVisible();
    await expect(canvas.getByText("Device language")).toBeVisible();
    await expect(canvas.getByText("en")).toBeVisible();
    await expect(canvas.getByText("Version")).toBeVisible();
    await expect(canvas.getByText("v0.12.0")).toBeVisible();

    await expect(
      canvas.getByRole("link", { name: "User Guide" }),
    ).toHaveAttribute("href", "/en/guide/");
    await expect(
      canvas.getByRole("link", { name: "API Explorer" }),
    ).toHaveAttribute("href", "/en/api-explorer/");
    await expect(
      canvas.getByRole("link", { name: "Rust API" }),
    ).toHaveAttribute("href", "/en/api/cadmus_core/");

    const settings = canvas.getByRole("button", { name: "Settings" });
    const logs = canvas.getByRole("button", { name: "Logs" });
    const ota = canvas.getByRole("button", { name: "OTA update" });
    const dictionaries = canvas.getByRole("button", { name: "Dictionaries" });

    await userEvent.click(settings);
    await expect(args.onSettings).toHaveBeenCalledOnce();
    await expect(args.onLogs).not.toHaveBeenCalled();
    await expect(args.onOta).not.toHaveBeenCalled();

    await userEvent.click(logs);
    await expect(args.onLogs).toHaveBeenCalledOnce();
    await expect(args.onSettings).toHaveBeenCalledOnce();
    await expect(args.onOta).not.toHaveBeenCalled();

    await userEvent.click(ota);
    await expect(args.onOta).toHaveBeenCalledOnce();
    await expect(args.onSettings).toHaveBeenCalledOnce();
    await expect(args.onLogs).toHaveBeenCalledOnce();
    await userEvent.click(dictionaries);
    await expect(args.onDictionaries).toHaveBeenCalledOnce();

    settings.focus();
    await userEvent.keyboard("{Enter}");
    await expect(args.onSettings).toHaveBeenCalledTimes(2);
    await expect(args.onLogs).toHaveBeenCalledOnce();
    await expect(args.onOta).toHaveBeenCalledOnce();
    await expect(args.onDictionaries).toHaveBeenCalledOnce();
    await settle();
  },
};
