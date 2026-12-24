import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import { AreaSwitcher, type AreaSwitcherProps, type SiteArea } from "./index";

type Args = AreaSwitcherProps;
type Play = NonNullable<StoryObj<Args>["play"]>;

const meta: Meta<Args> = {
  title: "Site/AreaSwitcher",
  component: AreaSwitcher,
  parameters: { layout: "centered" },
  args: {
    current: "docs",
    deviceConnected: false,
    deviceCheck: fn(async () => false),
  },
  argTypes: { deviceCheck: { control: false } },
};

export default meta;
type Story = StoryObj<Args>;

const AREA_NAMES: Record<SiteArea, string> = {
  docs: "Docs",
  api: "API explorer",
  companion: "Companion",
  settings: "Settings",
  logs: "Logs",
  ota: "OTA update",
};

function triggerName(current: SiteArea) {
  return `${AREA_NAMES[current]}, switch area`;
}

async function openMenu(
  canvasElement: HTMLElement,
  current: SiteArea = "docs",
) {
  await userEvent.click(
    within(canvasElement).getByRole("button", { name: triggerName(current) }),
  );
  await waitFor(() =>
    expect(within(document.body).getByRole("menu")).toBeVisible(),
  );
  return within(document.body);
}

async function closeMenu(
  canvasElement: HTMLElement,
  current: SiteArea = "docs",
) {
  await userEvent.click(
    within(canvasElement).getByRole("button", { name: triggerName(current) }),
  );
  await waitFor(() =>
    expect(within(document.body).queryByRole("menu")).toBeNull(),
  );
}

function expectNoCompanionItems() {
  const scope = within(document.body);
  expect(scope.queryByRole("menuitem", { name: "Settings" })).toBeNull();
  expect(scope.queryByRole("menuitem", { name: "Logs" })).toBeNull();
  expect(scope.queryByRole("menuitem", { name: "OTA update" })).toBeNull();
  expect(scope.getByRole("menuitem", { name: "Docs" })).toBeVisible();
}

function expectCompanionItems() {
  const scope = within(document.body);
  expect(scope.getByRole("menuitem", { name: "Settings" })).toBeVisible();
  expect(scope.getByRole("menuitem", { name: "Logs" })).toBeVisible();
  expect(scope.getByRole("menuitem", { name: "OTA update" })).toBeVisible();
}

function expectAreaItems(current: SiteArea) {
  const scope = within(document.body);
  const docs = scope.getByRole("menuitem", { name: "Docs" });
  const api = scope.getByRole("menuitem", { name: "API explorer" });
  const rust = scope.getByRole("menuitem", { name: "Rust API" });
  expect(docs).toHaveAttribute("href", "/en/guide/");
  expect(api).toHaveAttribute("href", "/en/api-explorer/");
  expect(rust).toHaveAttribute("href", "/en/api/cadmus_core/");
  if (current === "docs") {
    expect(docs).toHaveAttribute("aria-current", "page");
  } else {
    expect(docs).not.toHaveAttribute("aria-current");
  }
  if (current === "api") {
    expect(api).toHaveAttribute("aria-current", "page");
  } else {
    expect(api).not.toHaveAttribute("aria-current");
  }
  expect(rust).not.toHaveAttribute("aria-current");
}

async function expectHostedMenu(
  args: Args,
  canvasElement: HTMLElement,
  current: SiteArea = "docs",
) {
  await openMenu(canvasElement, current);
  expectNoCompanionItems();
  expectAreaItems(current);
  await waitFor(() => expect(args.deviceCheck).toHaveBeenCalledOnce());
  await closeMenu(canvasElement, current);
  await openMenu(canvasElement, current);
  expectNoCompanionItems();
  await expect(args.deviceCheck).toHaveBeenCalledOnce();
}

const hostedPlay: Play = async ({ args, canvasElement }) => {
  await expectHostedMenu(args, canvasElement);
};

export const Hosted: Story = {
  args: { deviceCheck: fn(async () => false) },
  play: hostedPlay,
};

export const HostedCompanionAddress: Story = {
  args: {
    current: "companion",
    onSelect: {
      settings: fn(),
      logs: fn(),
      ota: fn(),
    },
    deviceCheck: fn(async () => false),
  },
  play: async ({ args, canvasElement }) => {
    const consoleError = fn();
    const originalConsoleError = console.error;
    console.error = consoleError;
    try {
      await expectHostedMenu(args, canvasElement, "companion");
    } finally {
      console.error = originalConsoleError;
    }
    expect(consoleError).not.toHaveBeenCalled();
    expect(args.onSelect?.settings).not.toHaveBeenCalled();
    expect(args.onSelect?.logs).not.toHaveBeenCalled();
    expect(args.onSelect?.ota).not.toHaveBeenCalled();
  },
};

export const Device: Story = {
  args: { deviceCheck: fn(async () => true) },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement);
    await waitFor(() => expectCompanionItems());
    await expect(args.deviceCheck).toHaveBeenCalledOnce();
    const scope = within(document.body);
    expect(scope.getByRole("group", { name: "This device" })).toBeVisible();
    expect(scope.getByRole("menuitem", { name: "Settings" })).toHaveAttribute(
      "href",
      "/en/companion/#settings",
    );
    expect(scope.getByRole("menuitem", { name: "Logs" })).toHaveAttribute(
      "href",
      "/en/companion/#logs",
    );
    expect(scope.getByRole("menuitem", { name: "OTA update" })).toHaveAttribute(
      "href",
      "/en/companion/#ota",
    );
    expect(scope.getByRole("menuitem", { name: "Docs" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(
      scope.getByRole("menuitem", { name: "Settings" }),
    ).not.toHaveAttribute("aria-current");
  },
};

export const EstablishedConnection: Story = {
  args: {
    deviceConnected: true,
    deviceCheck: fn(async () => false),
  },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement);
    expectCompanionItems();
    await expect(args.deviceCheck).not.toHaveBeenCalled();
  },
};

export const FailedCheck: Story = {
  args: {
    deviceCheck: fn(async () => {
      throw new Error("Hosted origin");
    }),
  },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement);
    await waitFor(() => expect(args.deviceCheck).toHaveBeenCalledOnce());
    expectNoCompanionItems();
    await closeMenu(canvasElement);
    await openMenu(canvasElement);
    expectNoCompanionItems();
    await expect(args.deviceCheck).toHaveBeenCalledOnce();
  },
};

const { promise: neverServed } = Promise.withResolvers<boolean>();

export const SlowCheck: Story = {
  args: { deviceCheck: fn(() => neverServed) },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement);
    expectNoCompanionItems();
    const wait = Promise.withResolvers<void>();
    setTimeout(wait.resolve, 3200);
    await wait.promise;
    expectNoCompanionItems();
    await closeMenu(canvasElement);
    await openMenu(canvasElement);
    expectNoCompanionItems();
    await expect(args.deviceCheck).toHaveBeenCalledOnce();
  },
};

export const ReopeningOneCheck: Story = {
  args: { deviceCheck: fn(async () => true) },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement);
    await waitFor(() => expectCompanionItems());
    await closeMenu(canvasElement);
    await openMenu(canvasElement);
    expectCompanionItems();
    await expect(args.deviceCheck).toHaveBeenCalledOnce();
  },
};

export const Keyboard: Story = {
  play: async ({ canvasElement }) => {
    const trigger = within(canvasElement).getByRole("button", {
      name: "Docs, switch area",
    });
    trigger.focus();
    await userEvent.keyboard("{Enter}");
    await waitFor(() =>
      expect(within(document.body).getByRole("menu")).toBeVisible(),
    );
    const items = within(document.body);
    const docs = items.getByRole("menuitem", { name: "Docs" });
    const api = items.getByRole("menuitem", { name: "API explorer" });
    await waitFor(() => expect(docs).toHaveFocus());
    await userEvent.keyboard("{ArrowDown}");
    await waitFor(() => expect(api).toHaveFocus());
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
    await waitFor(() => expect(trigger).toHaveFocus());
  },
};
