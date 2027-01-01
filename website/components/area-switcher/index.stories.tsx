import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import {
  expect,
  fireEvent,
  fn,
  userEvent,
  waitFor,
  within,
} from "storybook/test";
import { AreaSwitcher, type AreaSwitcherProps, type SiteArea } from "./index";

type Args = AreaSwitcherProps;
type Play = NonNullable<StoryObj<Args>["play"]>;

const meta: Meta<Args> = {
  title: "Site/AreaSwitcher",
  component: AreaSwitcher,
  parameters: {
    layout: "centered",
    viewport: {
      options: {
        low: {
          name: "Low window",
          styles: { width: "1024px", height: "260px" },
          type: "desktop",
        },
      },
    },
  },
  args: {
    current: "docs",
    deviceConnected: false,
    deviceCheck: fn(async () => false),
  },
  argTypes: { deviceCheck: { control: false } },
};

export default meta;
type Story = StoryObj<Args>;

const lowViewport = {
  viewport: { value: "low", isRotated: false },
};

const AREA_NAMES: Record<SiteArea, string> = {
  home: "Menu",
  docs: "Docs",
  api: "API explorer",
  companion: "Overview",
  settings: "Settings",
  logs: "Logs",
  ota: "OTA update",
  dictionaries: "Dictionaries",
};

function triggerName(current: SiteArea) {
  return current === "home"
    ? AREA_NAMES.home
    : `${AREA_NAMES[current]}, switch area`;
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
  expect(scope.queryByRole("menuitem", { name: "Overview" })).toBeNull();
  expect(scope.queryByRole("menuitem", { name: "Settings" })).toBeNull();
  expect(scope.queryByRole("menuitem", { name: "Logs" })).toBeNull();
  expect(scope.queryByRole("menuitem", { name: "OTA update" })).toBeNull();
  expect(scope.queryByRole("menuitem", { name: "Dictionaries" })).toBeNull();
  expect(scope.queryByRole("group", { name: "This device" })).toBeNull();
  expect(scope.getByRole("menuitem", { name: "Docs" })).toBeVisible();
}

async function expectCompanionItems() {
  await waitFor(() => {
    const scope = within(document.body);
    expect(scope.getByRole("menuitem", { name: "Overview" })).toBeVisible();
    expect(scope.getByRole("menuitem", { name: "Settings" })).toBeVisible();
    expect(scope.getByRole("menuitem", { name: "Logs" })).toBeVisible();
    expect(scope.getByRole("menuitem", { name: "OTA update" })).toBeVisible();
    expect(scope.getByRole("menuitem", { name: "Dictionaries" })).toBeVisible();
  });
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
  const home = within(document.body).queryByRole("menuitem", {
    name: "Home",
  });
  if (current === "home") {
    expect(home).toBeNull();
  } else {
    expect(home).not.toBeNull();
    const entry = within(document.body).getByRole("menuitem", {
      name: "Home",
    });
    expect(entry).toHaveAttribute("href", "/en/");
    expect(entry).not.toHaveAttribute("aria-current");
  }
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

export const Home: Story = {
  args: { current: "home", deviceCheck: fn(async () => false) },
  play: async ({ args, canvasElement }) => {
    expect(
      within(canvasElement).getByRole("button", { name: "Menu" }),
    ).toBeVisible();
    await expectHostedMenu(args, canvasElement, "home");
  },
};

export const HostedCompanionAddress: Story = {
  args: {
    current: "companion",
    onSelect: {
      companion: fn(),
      settings: fn(),
      logs: fn(),
      ota: fn(),
      dictionaries: fn(),
    },
    deviceCheck: fn(async () => false),
  },
  play: async ({ args, canvasElement }) => {
    await expectHostedMenu(args, canvasElement, "companion");
    expect(args.onSelect?.companion).not.toHaveBeenCalled();
    expect(args.onSelect?.settings).not.toHaveBeenCalled();
    expect(args.onSelect?.logs).not.toHaveBeenCalled();
    expect(args.onSelect?.ota).not.toHaveBeenCalled();
    expect(args.onSelect?.dictionaries).not.toHaveBeenCalled();
  },
};

export const Device: Story = {
  args: { deviceCheck: fn(async () => true) },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement);
    await expectCompanionItems();
    await expect(args.deviceCheck).toHaveBeenCalledOnce();
    const scope = within(document.body);
    expect(scope.getByRole("group", { name: "This device" })).toBeVisible();
    expect(scope.queryByRole("menuitem", { name: "Home" })).toBeNull();
    expect(scope.getByRole("menuitem", { name: "Overview" })).toHaveAttribute(
      "href",
      "/en/companion/",
    );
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
    expect(
      scope.getByRole("menuitem", { name: "Dictionaries" }),
    ).toHaveAttribute("href", "/en/companion/#dictionaries");
    expect(scope.getByRole("menuitem", { name: "Docs" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(
      scope.getByRole("menuitem", { name: "Overview" }),
    ).not.toHaveAttribute("aria-current");
    expect(
      scope.getByRole("menuitem", { name: "Settings" }),
    ).not.toHaveAttribute("aria-current");
  },
};

export const DeviceHome: Story = {
  args: {
    current: "home",
    deviceConnected: true,
    deviceCheck: fn(async () => false),
  },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement, "home");
    await expectCompanionItems();
    const scope = within(document.body);
    expect(scope.queryByRole("menuitem", { name: "Home" })).toBeNull();
    expect(scope.getByRole("menuitem", { name: "Docs" })).toBeVisible();
    await expect(args.deviceCheck).not.toHaveBeenCalled();
  },
};

export const EstablishedConnection: Story = {
  args: {
    deviceConnected: true,
    deviceCheck: fn(async () => false),
  },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement);
    await expectCompanionItems();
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
    await expectCompanionItems();
    await closeMenu(canvasElement);
    await openMenu(canvasElement);
    await expectCompanionItems();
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
    const home = items.getByRole("menuitem", { name: "Home" });
    const docs = items.getByRole("menuitem", { name: "Docs" });
    await waitFor(() => expect(home).toHaveFocus());
    await userEvent.keyboard("{ArrowDown}");
    await waitFor(() => expect(docs).toHaveFocus());
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
    await waitFor(() => expect(trigger).toHaveFocus());
  },
};

export const Hover: Story = {
  play: async ({ canvasElement }) => {
    const trigger = within(canvasElement).getByRole("button", {
      name: "Docs, switch area",
    });
    await userEvent.hover(trigger);
    await waitFor(() =>
      expect(within(document.body).getByRole("menu")).toBeVisible(),
    );
    const docs = within(document.body).getByRole("menuitem", {
      name: "Docs",
    });
    await userEvent.hover(docs);
    expect(within(document.body).getByRole("menu")).toBeVisible();
    await userEvent.unhover(docs);
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
  },
};

export const HoverThenClick: Story = {
  play: async ({ canvasElement }) => {
    const trigger = within(canvasElement).getByRole("button", {
      name: "Docs, switch area",
    });
    await userEvent.hover(trigger);
    await waitFor(() =>
      expect(within(document.body).getByRole("menu")).toBeVisible(),
    );
    await userEvent.click(trigger);
    const wait = Promise.withResolvers<void>();
    setTimeout(wait.resolve, 300);
    await wait.promise;
    expect(within(document.body).getByRole("menu")).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
  },
};

export const OutsidePress: Story = {
  play: async ({ canvasElement }) => {
    await openMenu(canvasElement);
    fireEvent.pointerDown(document.body);
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
  },
};

export const LongMenuScroll: Story = {
  args: { deviceConnected: true, deviceCheck: fn(async () => false) },
  globals: lowViewport,
  play: async ({ canvasElement }) => {
    await openMenu(canvasElement);
    await expectCompanionItems();
    const scope = within(document.body);
    const menu = scope.getByRole("menu");
    expect(menu.scrollHeight).toBeGreaterThan(menu.clientHeight);
    const last = scope.getByRole("menuitem", { name: "Dictionaries" });
    last.scrollIntoView({ block: "nearest" });
    await waitFor(() => {
      expect(menu.scrollTop).toBeGreaterThan(0);
      const menuRect = menu.getBoundingClientRect();
      const lastRect = last.getBoundingClientRect();
      expect(lastRect.top).toBeGreaterThanOrEqual(menuRect.top - 1);
      expect(lastRect.bottom).toBeLessThanOrEqual(menuRect.bottom + 1);
    });
  },
};

function companionSpies() {
  return {
    companion: fn(),
    settings: fn(),
    logs: fn(),
    ota: fn(),
    dictionaries: fn(),
  };
}

export const CompanionOverview: Story = {
  args: {
    current: "companion",
    deviceConnected: true,
    onSelect: companionSpies(),
    deviceCheck: fn(async () => false),
  },
  play: async ({ args, canvasElement }) => {
    const trigger = within(canvasElement).getByRole("button", {
      name: "Overview, switch area",
    });
    expect(trigger).toHaveTextContent("Overview");
    await openMenu(canvasElement, "companion");
    await expectCompanionItems();
    const scope = within(document.body);
    expect(scope.queryByRole("menuitem", { name: "Home" })).toBeNull();
    const overview = scope.getByRole("menuitem", { name: "Overview" });
    expect(overview).toHaveAttribute("aria-current", "page");
    expect(overview).toHaveAttribute("href", "/en/companion/");
    expect(
      scope.getByRole("menuitem", { name: "Settings" }),
    ).not.toHaveAttribute("aria-current");
    expect(scope.getByRole("menuitem", { name: "Logs" })).not.toHaveAttribute(
      "aria-current",
    );
    expect(
      scope.getByRole("menuitem", { name: "OTA update" }),
    ).not.toHaveAttribute("aria-current");

    await userEvent.click(overview);
    expect(args.onSelect?.companion).toHaveBeenCalledOnce();
    expect(args.onSelect?.settings).not.toHaveBeenCalled();
    expect(args.onSelect?.logs).not.toHaveBeenCalled();
    expect(args.onSelect?.ota).not.toHaveBeenCalled();
    expect(args.onSelect?.dictionaries).not.toHaveBeenCalled();
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
  },
};

export const CompanionSettings: Story = {
  args: {
    current: "settings",
    deviceConnected: true,
    onSelect: companionSpies(),
    deviceCheck: fn(async () => false),
  },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement, "settings");
    const scope = within(document.body);
    const settings = scope.getByRole("menuitem", { name: "Settings" });
    expect(settings).toHaveAttribute("aria-current", "page");
    expect(settings).toHaveAttribute("href", "/en/companion/#settings");
    expect(
      scope.getByRole("menuitem", { name: "Overview" }),
    ).not.toHaveAttribute("aria-current");
    expect(scope.getByRole("menuitem", { name: "Logs" })).not.toHaveAttribute(
      "aria-current",
    );
    expect(
      scope.getByRole("menuitem", { name: "OTA update" }),
    ).not.toHaveAttribute("aria-current");
    await userEvent.click(settings);
    expect(args.onSelect?.settings).toHaveBeenCalledOnce();
    expect(args.onSelect?.companion).not.toHaveBeenCalled();
    expect(args.onSelect?.logs).not.toHaveBeenCalled();
    expect(args.onSelect?.ota).not.toHaveBeenCalled();
    expect(args.onSelect?.dictionaries).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
  },
};

export const CompanionLogs: Story = {
  args: {
    current: "logs",
    deviceConnected: true,
    onSelect: companionSpies(),
    deviceCheck: fn(async () => false),
  },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement, "logs");
    const scope = within(document.body);
    const logs = scope.getByRole("menuitem", { name: "Logs" });
    expect(logs).toHaveAttribute("aria-current", "page");
    expect(logs).toHaveAttribute("href", "/en/companion/#logs");
    expect(
      scope.getByRole("menuitem", { name: "Overview" }),
    ).not.toHaveAttribute("aria-current");
    expect(
      scope.getByRole("menuitem", { name: "Settings" }),
    ).not.toHaveAttribute("aria-current");
    expect(
      scope.getByRole("menuitem", { name: "OTA update" }),
    ).not.toHaveAttribute("aria-current");
    await userEvent.click(logs);
    expect(args.onSelect?.logs).toHaveBeenCalledOnce();
    expect(args.onSelect?.companion).not.toHaveBeenCalled();
    expect(args.onSelect?.settings).not.toHaveBeenCalled();
    expect(args.onSelect?.ota).not.toHaveBeenCalled();
    expect(args.onSelect?.dictionaries).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
  },
};

export const CompanionOta: Story = {
  args: {
    current: "ota",
    deviceConnected: true,
    onSelect: companionSpies(),
    deviceCheck: fn(async () => false),
  },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement, "ota");
    const scope = within(document.body);
    const ota = scope.getByRole("menuitem", { name: "OTA update" });
    expect(ota).toHaveAttribute("aria-current", "page");
    expect(ota).toHaveAttribute("href", "/en/companion/#ota");
    expect(
      scope.getByRole("menuitem", { name: "Overview" }),
    ).not.toHaveAttribute("aria-current");
    expect(
      scope.getByRole("menuitem", { name: "Settings" }),
    ).not.toHaveAttribute("aria-current");
    expect(scope.getByRole("menuitem", { name: "Logs" })).not.toHaveAttribute(
      "aria-current",
    );
    await userEvent.click(ota);
    expect(args.onSelect?.ota).toHaveBeenCalledOnce();
    expect(args.onSelect?.companion).not.toHaveBeenCalled();
    expect(args.onSelect?.settings).not.toHaveBeenCalled();
    expect(args.onSelect?.logs).not.toHaveBeenCalled();
    expect(args.onSelect?.dictionaries).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
  },
};

export const CompanionDictionaries: Story = {
  args: {
    current: "dictionaries",
    deviceConnected: true,
    onSelect: companionSpies(),
    deviceCheck: fn(async () => false),
  },
  play: async ({ args, canvasElement }) => {
    await openMenu(canvasElement, "dictionaries");
    const scope = within(document.body);
    const dictionaries = scope.getByRole("menuitem", { name: "Dictionaries" });
    expect(dictionaries).toHaveAttribute("aria-current", "page");
    expect(dictionaries).toHaveAttribute("href", "/en/companion/#dictionaries");
    for (const name of ["Overview", "Settings", "Logs", "OTA update"]) {
      expect(scope.getByRole("menuitem", { name })).not.toHaveAttribute(
        "aria-current",
      );
    }
    await userEvent.click(dictionaries);
    expect(args.onSelect?.dictionaries).toHaveBeenCalledOnce();
    expect(args.onSelect?.companion).not.toHaveBeenCalled();
    expect(args.onSelect?.settings).not.toHaveBeenCalled();
    expect(args.onSelect?.logs).not.toHaveBeenCalled();
    expect(args.onSelect?.ota).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(within(document.body).queryByRole("menu")).toBeNull(),
    );
  },
};
