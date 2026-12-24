import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import {
  expect,
  fireEvent,
  fn,
  userEvent,
  waitFor,
  within,
} from "storybook/test";
import { settle } from "@/lib/story-test";
import { CompanionTopBar } from "./index";

const meta: Meta<typeof CompanionTopBar> = {
  title: "Companion/TopBar",
  component: CompanionTopBar,
  tags: ["visual"],
  parameters: { layout: "fullscreen" },
  args: {
    view: "home",
    version: "v0.12.0",
    deviceConnected: true,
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

async function openSwitcher(canvasElement: HTMLElement, name: string) {
  const trigger = within(canvasElement).getByRole("button", { name });
  await userEvent.click(trigger);
  await waitFor(() =>
    expect(within(document.body).getByRole("menu")).toBeVisible(),
  );
  return trigger;
}

async function expectClosed() {
  await waitFor(() =>
    expect(within(document.body).queryByRole("menu")).toBeNull(),
  );
}

export const Home: Story = {
  args: spies(),
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const title = canvas.getByRole("button", { name: "Cadmus v0.12.0" });
    const trigger = canvas.getByRole("button", {
      name: "Companion, switch area",
    });
    expect(trigger).toHaveAttribute("aria-haspopup", "menu");
    expect(trigger).toHaveAttribute("aria-expanded", "false");

    await userEvent.click(title);
    expect(args.onHome).toHaveBeenCalledOnce();
    expect(args.onSettings).not.toHaveBeenCalled();
    expect(args.onLogs).not.toHaveBeenCalled();
    expect(args.onOta).not.toHaveBeenCalled();

    await openSwitcher(canvasElement, "Companion, switch area");
    expect(trigger).toHaveAttribute("aria-expanded", "true");
    const body = within(document.body);
    expect(body.getByRole("menuitem", { name: "Docs" })).toHaveAttribute(
      "href",
      "/en/guide/",
    );
    expect(
      body.getByRole("menuitem", { name: "API explorer" }),
    ).toHaveAttribute("href", "/en/api-explorer/");
    expect(body.getByRole("menuitem", { name: "Rust API" })).toHaveAttribute(
      "href",
      "/en/api/cadmus_core/",
    );
    expect(body.getByRole("menuitem", { name: "Docs" })).not.toHaveAttribute(
      "aria-current",
    );
    expect(
      body.getByRole("menuitem", { name: "API explorer" }),
    ).not.toHaveAttribute("aria-current");
    expect(body.getByRole("group", { name: "This device" })).toBeVisible();
    expect(body.getByRole("menuitem", { name: "Settings" })).toHaveAttribute(
      "href",
      "/en/companion/#settings",
    );
    expect(body.getByRole("menuitem", { name: "Logs" })).toHaveAttribute(
      "href",
      "/en/companion/#logs",
    );
    expect(body.getByRole("menuitem", { name: "OTA update" })).toHaveAttribute(
      "href",
      "/en/companion/#ota",
    );

    await userEvent.click(body.getByRole("menuitem", { name: "Settings" }));
    expect(args.onSettings).toHaveBeenCalledOnce();
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    await expectClosed();

    await openSwitcher(canvasElement, "Companion, switch area");
    await userEvent.click(
      within(document.body).getByRole("menuitem", { name: "Logs" }),
    );
    expect(args.onLogs).toHaveBeenCalledOnce();
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    await expectClosed();

    await openSwitcher(canvasElement, "Companion, switch area");
    await userEvent.click(
      within(document.body).getByRole("menuitem", { name: "OTA update" }),
    );
    expect(args.onOta).toHaveBeenCalledOnce();
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    expect(args.onHome).toHaveBeenCalledOnce();
    await expectClosed();

    await openSwitcher(canvasElement, "Companion, switch area");
    await userEvent.keyboard("{Escape}");
    await expectClosed();
    await waitFor(() => expect(trigger).toHaveFocus());

    await openSwitcher(canvasElement, "Companion, switch area");
    fireEvent.pointerDown(document.body);
    await expectClosed();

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
  args: { view: "settings", ...spies() },
  play: async ({ args, canvasElement }) => {
    const trigger = await openSwitcher(canvasElement, "Settings, switch area");
    const menu = within(document.body);
    const settings = menu.getByRole("menuitem", { name: "Settings" });
    expect(settings).toHaveAttribute("aria-current", "page");
    expect(settings).toHaveAttribute("href", "/en/companion/#settings");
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
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    await expectClosed();
    await settle();
  },
};

export const Logs: Story = {
  args: { view: "logs", ...spies() },
  play: async ({ args, canvasElement }) => {
    const trigger = await openSwitcher(canvasElement, "Logs, switch area");
    const menu = within(document.body);
    const logs = menu.getByRole("menuitem", { name: "Logs" });
    expect(logs).toHaveAttribute("aria-current", "page");
    expect(logs).toHaveAttribute("href", "/en/companion/#logs");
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
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    await expectClosed();
    await settle();
  },
};

export const Ota: Story = {
  args: { view: "ota", ...spies() },
  play: async ({ args, canvasElement }) => {
    const trigger = await openSwitcher(
      canvasElement,
      "OTA update, switch area",
    );
    const menu = within(document.body);
    const ota = menu.getByRole("menuitem", { name: "OTA update" });
    expect(ota).toHaveAttribute("aria-current", "page");
    expect(ota).toHaveAttribute("href", "/en/companion/#ota");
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
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    await expectClosed();
    await settle();
  },
};
