import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import { RootProvider } from "fumadocs-ui/provider/next";
import { type ComponentProps, type ReactNode, useEffect } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import enMessages from "../../messages/en.json";
import { GuideSearchDialog } from "../guide/search/dialog";
import { fumadocsTranslations } from "@/lib/fumadocs-labels";
import { guideSearchHotKey } from "@/lib/guide-search-hotkey";
import { settle } from "@/lib/story-test";
import "../../app/(explorer)/[locale]/explorer.css";
import { ApiExplorer, type ApiExplorerApi } from "./index";
import type { OpenAPISpec } from "./navigation";

type Args = ComponentProps<typeof ApiExplorer> & {
  fragment: string;
};

const PING_FRAGMENT = "post-cadmus-api-internal-v1-placeholder-ping";
const STATUS_FRAGMENT = "get-cadmus-api-public-v1-status-getstatus";

const spec: OpenAPISpec = {
  openapi: "3.2.0",
  info: {
    title: "Cadmus API",
    version: "v0.12.0",
    description:
      "Controls settings, files and updates on a Kobo running Cadmus.",
  },
  servers: [{ url: "/" }],
  tags: [
    {
      name: "cadmus.api.internal.v1.Placeholder",
      description: "Development endpoints used to check the RPC wiring.",
    },
    {
      name: "cadmus.api.public.v1.Status",
      description: "Reports the version and state of the running device.",
    },
  ],
  components: {
    securitySchemes: {
      bearerAuth: {
        type: "http",
        scheme: "bearer",
        description: "The 6-digit code from the Companion menu.",
      },
    },
  },
  paths: {
    "/cadmus.api.internal.v1.Placeholder/Ping": {
      post: {
        tags: ["cadmus.api.internal.v1.Placeholder"],
        summary: "Ping",
        description: "Echoes a message back to the caller.",
        security: [{ bearerAuth: [] }],
        requestBody: {
          required: true,
          content: {
            "application/json": {
              schema: {
                type: "object",
                properties: {
                  message: {
                    type: "string",
                    description: "Text to echo back.",
                  },
                },
              },
            },
          },
        },
        responses: {
          "200": {
            description: "The echoed message.",
            content: {
              "application/json": {
                schema: {
                  type: "object",
                  properties: {
                    message: { type: "string" },
                  },
                },
              },
            },
          },
        },
      },
    },
    "/cadmus.api.public.v1.Status/GetStatus": {
      get: {
        tags: ["cadmus.api.public.v1.Status"],
        summary: "Get status",
        description: "Returns the device hostname, version and uptime.",
        responses: {
          "200": {
            description: "Current device status.",
            content: {
              "application/json": {
                schema: {
                  type: "object",
                  properties: {
                    hostname: { type: "string" },
                    version: {
                      type: "object",
                      properties: {
                        version: { type: "string" },
                        commit: { type: "string" },
                      },
                    },
                  },
                },
              },
            },
          },
        },
      },
    },
  },
};

function apiWith(overrides: Partial<ApiExplorerApi>): ApiExplorerApi {
  return {
    loadSpec: async () => spec,
    isServedByDevice: async () => false,
    ...overrides,
  };
}

function deviceApi(): ApiExplorerApi {
  return apiWith({
    loadSpec: fn(async () => spec),
    isServedByDevice: fn(async () => true),
  });
}

const translations = fumadocsTranslations(
  enMessages.guide as Parameters<typeof fumadocsTranslations>[0],
  enMessages.guideSearch as Parameters<typeof fumadocsTranslations>[1],
);

const withFumadocs: Decorator = (Story) => (
  <RootProvider
    search={{ SearchDialog: GuideSearchDialog, hotKey: guideSearchHotKey }}
    i18n={{ translations }}
    theme={{ hotKey: false, attribute: ["class", "data-mode"] }}
  >
    <Story />
  </RootProvider>
);

function ClearHashOnUnmount({ children }: { children: ReactNode }) {
  useEffect(
    () => () => {
      if (window.location.hash) {
        window.history.replaceState(
          null,
          "",
          `${window.location.pathname}${window.location.search}`,
        );
      }
    },
    [],
  );
  return <>{children}</>;
}

const withFragment: Decorator = (Story, context) => {
  const fragment =
    typeof context.args.fragment === "string" ? context.args.fragment : "";
  const next = fragment ? `#${fragment}` : "";
  if (typeof window !== "undefined" && window.location.hash !== next) {
    window.history.replaceState(
      null,
      "",
      `${window.location.pathname}${window.location.search}${next}`,
    );
    window.dispatchEvent(new HashChangeEvent("hashchange"));
  }
  return (
    <ClearHashOnUnmount>
      <Story />
    </ClearHashOnUnmount>
  );
};

const meta: Meta<Args> = {
  title: "ApiExplorer/Page",
  component: ApiExplorer,
  tags: ["visual"],
  decorators: [withFumadocs, withFragment],
  parameters: {
    layout: "fullscreen",
    pageChrome: true,
    siteHeader: false,
    viewport: {
      options: {
        phone: {
          name: "Phone",
          styles: { width: "390px", height: "844px" },
          type: "mobile",
        },
      },
    },
  },
  beforeEach: () => {
    window.localStorage.removeItem("cadmus-docs-sidebar");
  },
  render: ({ fragment, ...props }) => (
    <ApiExplorer key={fragment} api={props.api} />
  ),
  args: {
    fragment: "",
    api: apiWith({}),
  },
  argTypes: {
    fragment: { control: "text" },
    api: { control: false },
  },
};

export default meta;
type Story = StoryObj<Args>;
type Play = NonNullable<Story["play"]>;

const phone = {
  viewport: { value: "phone", isRotated: false },
};

function sidebarIn(canvasElement: HTMLElement) {
  return canvasElement.querySelector<HTMLElement>('[data-sidebar="sidebar"]')!;
}

function operationLink(
  canvasElement: HTMLElement,
  fragment: string,
): HTMLElement | undefined {
  const href = `#${fragment}`;
  const sidebar = canvasElement.querySelector<HTMLElement>(
    '[data-sidebar="sidebar"]',
  );
  return Array.from(
    sidebar?.querySelectorAll<HTMLAnchorElement>("a[href]") ?? [],
  ).find((link) => link.getAttribute("href") === href);
}

async function openNavigation(canvasElement: HTMLElement) {
  if (!window.matchMedia("(max-width: 767px)").matches) return;
  await waitFor(() => {
    expect(sidebarIn(canvasElement)).toHaveAttribute("data-mobile", "true");
  });
  const sidebar = sidebarIn(canvasElement);
  if (sidebar.getAttribute("data-state") === "expanded") return;
  const topbar =
    canvasElement.querySelector<HTMLElement>("header.docs-topbar")!;
  await userEvent.click(
    within(topbar).getByRole("button", {
      name: enMessages.guide.openNavigation,
    }),
  );
  await waitFor(() => {
    expect(sidebarIn(canvasElement)).toHaveAttribute("data-state", "expanded");
  });
}

async function findOperationLink(canvasElement: HTMLElement, fragment: string) {
  let found: HTMLElement | undefined;
  await waitFor(() => {
    found = operationLink(canvasElement, fragment);
    expect(found).toBeDefined();
  });
  return found!;
}

/** Code samples render plain first and are coloured once Shiki has loaded. */
async function codeHighlighted(canvasElement: HTMLElement) {
  await waitFor(
    () => {
      const samples = Array.from(
        canvasElement.querySelectorAll<HTMLElement>("figure code"),
      );
      expect(samples.length).toBeGreaterThan(0);
      for (const sample of samples) {
        expect(sample.querySelector('[style*="--shiki"]')).not.toBeNull();
      }
    },
    { timeout: 5000 },
  );
}

const loadingPlay: Play = async ({ canvasElement }) => {
  const canvas = within(canvasElement);
  expect(await canvas.findByText("Loading the API document.")).toBeVisible();
  expect(canvas.getAllByText("API explorer").length).toBeGreaterThan(0);
  expect(canvas.queryByRole("link", { name: /Ping/ })).toBeNull();
  expect(canvas.queryByRole("link", { name: /Get status/ })).toBeNull();
  await settle();
};

const loadErrorPlay: Play = async ({ canvasElement }) => {
  const canvas = within(canvasElement);
  expect(
    await canvas.findByText("Could not load the API document."),
  ).toBeVisible();
  expect(canvas.queryByText("Loading the API document.")).toBeNull();
  expect(canvas.queryByRole("button", { name: /retry|try again/i })).toBeNull();
  expect(canvas.queryByRole("link", { name: /Ping/ })).toBeNull();
  expect(canvas.queryByRole("link", { name: /Get status/ })).toBeNull();
  await settle();
};

const overviewPlay: Play = async ({ canvasElement }) => {
  const canvas = within(canvasElement);
  expect(
    await canvas.findByRole("heading", { level: 1, name: "Cadmus API" }),
  ).toBeVisible();
  const isPhone = window.matchMedia("(max-width: 767px)").matches;
  await waitFor(() => {
    const sidebar = sidebarIn(canvasElement);
    expect(sidebar).toBeTruthy();
    if (isPhone) {
      expect(sidebar).toHaveAttribute("data-mobile", "true");
      expect(sidebar).toHaveAttribute("data-state", "collapsed");
    } else {
      expect(sidebar).not.toHaveAttribute("data-mobile");
      expect(sidebar).toHaveAttribute("data-state", "expanded");
    }
  });
  const sidebar = sidebarIn(canvasElement);
  expect(
    within(canvasElement).getByRole("button", {
      name: "API explorer, switch area",
    }),
  ).toBeVisible();
  if (!isPhone) {
    const layout = canvasElement.querySelector<HTMLElement>("#nd-docs-layout")!;
    expect(
      Math.abs(
        sidebar.getBoundingClientRect().left -
          layout.getBoundingClientRect().left,
      ),
    ).toBeLessThanOrEqual(1);
  }
  if (isPhone) {
    const topbar =
      canvasElement.querySelector<HTMLElement>("header.docs-topbar")!;
    expect(
      Math.abs(
        topbar.getBoundingClientRect().width -
          document.documentElement.clientWidth,
      ),
    ).toBeLessThanOrEqual(1);
  }
  const column = canvasElement.querySelector<HTMLElement>(
    "[class*='grid-area:main']",
  );
  expect(column).not.toBeNull();
  expect(column!.getBoundingClientRect().width).toBeLessThanOrEqual(900);
  const rootStyle = getComputedStyle(document.documentElement);
  expect(rootStyle.getPropertyValue("--color-fd-background").trim()).toBe(
    rootStyle.getPropertyValue("--color-kumo-base").trim(),
  );
  expect(rootStyle.getPropertyValue("--color-fd-foreground").trim()).toBe(
    rootStyle.getPropertyValue("--text-color-kumo-default").trim(),
  );
  expect(canvas.getByText("Version v0.12.0")).toBeVisible();
  expect(
    canvas.getByText(
      "Controls settings, files and updates on a Kobo running Cadmus.",
    ),
  ).toBeVisible();
  expect(
    canvas.getByText(
      "Calls run against the device that served this page. The companion code is already filled in.",
    ),
  ).toBeVisible();
  expect(
    canvas.getByText(
      "Settings and file calls need the 6-digit code from the Companion menu. Open the companion page first, or paste the code into the bearer field.",
    ),
  ).toBeVisible();
  expect(
    canvas.getByRole("heading", { level: 2, name: "Placeholder" }),
  ).toBeVisible();
  expect(
    canvas.getByRole("heading", { level: 2, name: "Status" }),
  ).toBeVisible();
  expect(
    canvas.getByText("Development endpoints used to check the RPC wiring."),
  ).toBeVisible();
  expect(
    canvas.getByText("Reports the version and state of the running device."),
  ).toBeVisible();
  const hrefs = Array.from(
    sidebar.querySelectorAll<HTMLAnchorElement>("a[href]"),
  ).map((link) => link.getAttribute("href"));
  expect(hrefs).toContain(`#${PING_FRAGMENT}`);
  expect(hrefs).toContain(`#${STATUS_FRAGMENT}`);
  const overviewLink = sidebar.querySelector<HTMLAnchorElement>(
    'a[aria-current="page"]',
  );
  expect(overviewLink).not.toBeNull();
  expect(overviewLink).toHaveAttribute("href", "#");
  expect(overviewLink).toHaveTextContent("Overview");
  await settle();
};

const collapsedPlay: Play = async ({ canvasElement }) => {
  const canvas = within(canvasElement);
  expect(
    await canvas.findByRole("heading", { level: 1, name: "Cadmus API" }),
  ).toBeVisible();
  const sidebar = sidebarIn(canvasElement);
  const box = canvasElement.querySelector<HTMLElement>(
    '[data-sidebar="content-container"]',
  )!;
  await waitFor(() => {
    expect(sidebar).toHaveAttribute("data-state", "expanded");
    expect(box.getBoundingClientRect().width).toBeGreaterThan(200);
  });
  const topbar =
    canvasElement.querySelector<HTMLElement>("header.docs-topbar")!;
  await userEvent.click(
    within(topbar).getByRole("button", {
      name: enMessages.guide.collapseNavigation,
    }),
  );
  await waitFor(() => {
    expect(sidebar).toHaveAttribute("data-state", "collapsed");
    expect(
      Math.abs(box.getBoundingClientRect().width - 57),
    ).toBeLessThanOrEqual(1);
  });
  expect(
    within(topbar).getByRole("button", {
      name: enMessages.guide.expandNavigation,
    }),
  ).toBeVisible();
  await settle();
};

const hostedOperationPlay: Play = async ({ canvasElement }) => {
  const canvas = within(canvasElement);
  expect(
    await canvas.findByRole("heading", { level: 2, name: /Ping/ }),
  ).toBeVisible();
  expect(
    canvas.getByText("Echoes a message back to the caller."),
  ).toBeVisible();
  expect(canvas.getByText("cadmus.api.internal.v1.Placeholder")).toBeVisible();
  expect(
    canvas.getByText("Development endpoints used to check the RPC wiring."),
  ).toBeVisible();
  const pingLink = await findOperationLink(canvasElement, PING_FRAGMENT);
  expect(pingLink).toHaveAttribute("aria-current", "page");
  expect(
    canvas.queryByRole("button", { name: /Try in Playground/i }),
  ).toBeNull();
  expect(canvas.queryByRole("button", { name: /^Send/ })).toBeNull();

  const statusLink = await findOperationLink(canvasElement, STATUS_FRAGMENT);
  const statusHref = statusLink.getAttribute("href");
  statusLink.addEventListener(
    "click",
    (event) => {
      event.preventDefault();
      if (statusHref) window.location.hash = statusHref;
    },
    { once: true },
  );
  await openNavigation(canvasElement);
  await userEvent.click(statusLink);
  await waitFor(() => expect(window.location.hash).toBe(`#${STATUS_FRAGMENT}`));
  expect(
    await canvas.findByRole("heading", { level: 2, name: /Get status/ }),
  ).toBeVisible();
  expect(canvas.getByText("cadmus.api.public.v1.Status")).toBeVisible();
  expect(
    canvas.getByText("Returns the device hostname, version and uptime."),
  ).toBeVisible();
  expect(
    canvas.getByText("Reports the version and state of the running device."),
  ).toBeVisible();
  expect(canvas.queryByText("Echoes a message back to the caller.")).toBeNull();
  expect(
    await findOperationLink(canvasElement, STATUS_FRAGMENT),
  ).toHaveAttribute("aria-current", "page");
  expect(
    await findOperationLink(canvasElement, PING_FRAGMENT),
  ).not.toHaveAttribute("aria-current");
  await codeHighlighted(canvasElement);
  await settle();
};

const backToOverviewPlay: Play = async ({ canvasElement }) => {
  const canvas = within(canvasElement);
  expect(
    await canvas.findByRole("heading", { level: 2, name: /Ping/ }),
  ).toBeVisible();
  const overviewLink = await findOperationLink(canvasElement, "");
  const overviewHref = overviewLink.getAttribute("href");
  overviewLink.addEventListener(
    "click",
    (event) => {
      event.preventDefault();
      if (overviewHref === "#") window.location.hash = "";
      else if (overviewHref) window.location.hash = overviewHref;
    },
    { once: true },
  );
  await userEvent.click(overviewLink);
  await waitFor(() => expect(window.location.hash).toBe(""));
  expect(
    await canvas.findByRole("heading", { level: 1, name: "Cadmus API" }),
  ).toBeVisible();
  await settle();
};

const checkRunningPlay: Play = async ({ canvasElement }) => {
  const canvas = within(canvasElement);
  expect(
    await canvas.findByRole("heading", { level: 2, name: /Ping/ }),
  ).toBeVisible();
  expect(
    canvas.getByText("Echoes a message back to the caller."),
  ).toBeVisible();
  expect(canvas.getByText("cadmus.api.internal.v1.Placeholder")).toBeVisible();
  expect(
    canvas.getByText("Development endpoints used to check the RPC wiring."),
  ).toBeVisible();
  expect(
    canvas.queryByRole("button", { name: /Try in Playground/i }),
  ).toBeNull();
  expect(canvas.queryByText("Could not load the API document.")).toBeNull();
  await codeHighlighted(canvasElement);
  await settle();
};

const deviceOperationPlay: Play = async ({ args, canvasElement }) => {
  const canvas = within(canvasElement);
  expect(
    await canvas.findByRole("heading", { level: 2, name: /Ping/ }),
  ).toBeVisible();
  expect(
    canvas.getByText("Echoes a message back to the caller."),
  ).toBeVisible();
  expect(
    canvas.getByRole("heading", { level: 2, name: "Placeholder" }),
  ).toBeVisible();
  expect(
    canvas.getByText("Development endpoints used to check the RPC wiring."),
  ).toBeVisible();
  expect(
    await canvas.findByRole("button", { name: /Try in Playground/i }),
  ).toBeVisible();
  const api = args.api;
  if (!api) throw new Error("DeviceOperation needs an api");
  expect(api.loadSpec).toHaveBeenCalledOnce();
  expect(api.isServedByDevice).toHaveBeenCalledOnce();
  expect(api.loadSpec).toHaveBeenCalledWith(expect.any(AbortSignal));
  expect(api.isServedByDevice).toHaveBeenCalledWith(expect.any(AbortSignal));
  await codeHighlighted(canvasElement);
  await settle();
};

export const Loading: Story = {
  args: {
    api: apiWith({
      loadSpec: () => new Promise<OpenAPISpec>(() => undefined),
    }),
  },
  play: loadingPlay,
};
export const PhoneLoading: Story = {
  args: { ...Loading.args },
  globals: phone,
  play: loadingPlay,
};

export const LoadError: Story = {
  args: {
    api: apiWith({
      loadSpec: async () => {
        throw new Error("Could not load the API document.");
      },
    }),
  },
  play: loadErrorPlay,
};
export const PhoneLoadError: Story = {
  args: { ...LoadError.args },
  globals: phone,
  play: loadErrorPlay,
};

export const Overview: Story = {
  play: overviewPlay,
};
export const PhoneOverview: Story = {
  globals: phone,
  play: overviewPlay,
};

export const Collapsed: Story = {
  play: collapsedPlay,
};

export const HostedOperation: Story = {
  args: {
    fragment: PING_FRAGMENT,
    api: apiWith({ isServedByDevice: async () => false }),
  },
  play: hostedOperationPlay,
};
export const PhoneHostedOperation: Story = {
  args: { ...HostedOperation.args },
  globals: phone,
  play: hostedOperationPlay,
};

export const BackToOverview: Story = {
  args: { ...HostedOperation.args },
  tags: ["!visual"],
  play: backToOverviewPlay,
};

export const CheckRunning: Story = {
  args: {
    fragment: PING_FRAGMENT,
    api: apiWith({
      isServedByDevice: () => new Promise<boolean>(() => undefined),
    }),
  },
  play: checkRunningPlay,
};
export const PhoneCheckRunning: Story = {
  args: { ...CheckRunning.args },
  globals: phone,
  play: checkRunningPlay,
};

export const DeviceOperation: Story = {
  args: {
    fragment: PING_FRAGMENT,
    api: deviceApi(),
  },
  play: deviceOperationPlay,
};
export const PhoneDeviceOperation: Story = {
  args: { ...DeviceOperation.args, api: deviceApi() },
  globals: phone,
  play: deviceOperationPlay,
};
