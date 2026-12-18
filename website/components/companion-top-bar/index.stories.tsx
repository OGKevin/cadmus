import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fireEvent, fn, userEvent, within } from "storybook/test";
import { settle } from "@/lib/story-test";
import { CompanionTopBar } from "./index";

const meta: Meta<typeof CompanionTopBar> = {
  title: "Companion/TopBar",
  component: CompanionTopBar,
  tags: ["visual"],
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

function spies() {
  return {
    onHome: fn(),
    onSettings: fn(),
    onLogs: fn(),
    onOta: fn(),
  };
}

export const Home: Story = {
  args: spies(),
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const title = canvas.getByRole("button", { name: "Cadmus v0.12.0" });
    const menuButton = canvas.getByRole("button", { name: "Menu" });
    expect(menuButton).toHaveAttribute("aria-haspopup", "menu");
    expect(menuButton).toHaveAttribute("aria-expanded", "false");

    await userEvent.click(title);
    expect(args.onHome).toHaveBeenCalledOnce();
    expect(args.onSettings).not.toHaveBeenCalled();
    expect(args.onLogs).not.toHaveBeenCalled();
    expect(args.onOta).not.toHaveBeenCalled();

    await userEvent.click(menuButton);
    expect(menuButton).toHaveAttribute("aria-expanded", "true");
    const menu = canvas.getByRole("menu", { name: "Menu" });
    const scope = within(menu);
    expect(scope.getByRole("menuitem", { name: "User Guide" })).toHaveAttribute(
      "href",
      "/en/guide/",
    );
    expect(
      scope.getByRole("menuitem", { name: "API Explorer" }),
    ).toHaveAttribute("href", "/en/api-explorer/");
    expect(scope.getByRole("menuitem", { name: "Rust API" })).toHaveAttribute(
      "href",
      "/en/api/cadmus_core/",
    );

    await userEvent.click(scope.getByRole("menuitem", { name: "Settings" }));
    expect(args.onSettings).toHaveBeenCalledOnce();
    expect(menuButton).toHaveAttribute("aria-expanded", "false");
    expect(canvas.queryByRole("menu")).toBeNull();

    await userEvent.click(menuButton);
    await userEvent.click(
      within(canvas.getByRole("menu")).getByRole("menuitem", {
        name: "Logs",
      }),
    );
    expect(args.onLogs).toHaveBeenCalledOnce();
    expect(menuButton).toHaveAttribute("aria-expanded", "false");

    await userEvent.click(menuButton);
    await userEvent.click(
      within(canvas.getByRole("menu")).getByRole("menuitem", {
        name: "OTA update",
      }),
    );
    expect(args.onOta).toHaveBeenCalledOnce();
    expect(menuButton).toHaveAttribute("aria-expanded", "false");
    expect(args.onHome).toHaveBeenCalledOnce();

    await userEvent.click(menuButton);
    await userEvent.keyboard("{Escape}");
    expect(canvas.queryByRole("menu")).toBeNull();
    expect(menuButton).toHaveFocus();

    await userEvent.click(menuButton);
    await fireEvent.pointerDown(document.body);
    expect(canvas.queryByRole("menu")).toBeNull();

    title.focus();
    await userEvent.keyboard("{Enter}");
    expect(args.onHome).toHaveBeenCalledTimes(2);

    await settle();
  },
};

export const NoVersion: Story = {
  args: { version: "", ...spies() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    expect(canvas.queryByRole("button", { name: /^Cadmus/ })).toBeNull();
    const home = canvas.getByRole("button", { name: "Home" });
    await userEvent.click(home);
    expect(args.onHome).toHaveBeenCalledOnce();
    await settle();
  },
};

export const Settings: Story = {
  args: { settingsCurrent: true, ...spies() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const menuButton = canvas.getByRole("button", { name: "Menu" });
    await userEvent.click(menuButton);
    const menu = within(canvas.getByRole("menu", { name: "Menu" }));
    const settings = menu.getByRole("menuitem", { name: "Settings" });
    expect(settings).toHaveAttribute("aria-current", "page");
    expect(menu.getByRole("menuitem", { name: "Logs" })).not.toHaveAttribute(
      "aria-current",
    );
    expect(
      menu.getByRole("menuitem", { name: "OTA update" }),
    ).not.toHaveAttribute("aria-current");

    await userEvent.click(settings);
    expect(args.onSettings).toHaveBeenCalledOnce();
    expect(args.onHome).not.toHaveBeenCalled();
    expect(args.onLogs).not.toHaveBeenCalled();
    expect(args.onOta).not.toHaveBeenCalled();
    expect(menuButton).toHaveAttribute("aria-expanded", "false");
    await settle();
  },
};

export const Logs: Story = {
  args: { logsCurrent: true, ...spies() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Menu" }));
    const menu = within(canvas.getByRole("menu", { name: "Menu" }));
    const logs = menu.getByRole("menuitem", { name: "Logs" });
    expect(logs).toHaveAttribute("aria-current", "page");
    expect(
      menu.getByRole("menuitem", { name: "Settings" }),
    ).not.toHaveAttribute("aria-current");
    expect(
      menu.getByRole("menuitem", { name: "OTA update" }),
    ).not.toHaveAttribute("aria-current");

    await userEvent.click(logs);
    expect(args.onLogs).toHaveBeenCalledOnce();
    expect(args.onHome).not.toHaveBeenCalled();
    expect(args.onSettings).not.toHaveBeenCalled();
    expect(args.onOta).not.toHaveBeenCalled();
    expect(canvas.queryByRole("menu")).toBeNull();
    await settle();
  },
};

export const Ota: Story = {
  args: { otaCurrent: true, ...spies() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Menu" }));
    const menu = within(canvas.getByRole("menu", { name: "Menu" }));
    const ota = menu.getByRole("menuitem", { name: "OTA update" });
    expect(ota).toHaveAttribute("aria-current", "page");
    expect(
      menu.getByRole("menuitem", { name: "Settings" }),
    ).not.toHaveAttribute("aria-current");
    expect(menu.getByRole("menuitem", { name: "Logs" })).not.toHaveAttribute(
      "aria-current",
    );

    await userEvent.click(ota);
    expect(args.onOta).toHaveBeenCalledOnce();
    expect(args.onHome).not.toHaveBeenCalled();
    expect(args.onSettings).not.toHaveBeenCalled();
    expect(args.onLogs).not.toHaveBeenCalled();
    expect(canvas.queryByRole("menu")).toBeNull();
    await settle();
  },
};
