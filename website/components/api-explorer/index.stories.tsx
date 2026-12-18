import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import { RootProvider } from "fumadocs-ui/provider/next";
import { type ComponentProps, type ReactNode, useEffect } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import { settle } from "@/lib/story-test";
import "../../app/(explorer)/[locale]/explorer.css";
import { ApiExplorer, type ApiExplorerApi } from "./index";
import type { OpenAPISpec } from "./navigation";

type Frame = "phone" | "desktop";
type Args = ComponentProps<typeof ApiExplorer> & {
  frame: Frame;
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

const withFumadocs: Decorator = (Story) => (
  <RootProvider
    search={{ enabled: false }}
    theme={{ hotKey: false, attribute: ["class", "data-mode"] }}
  >
    <Story />
  </RootProvider>
);

const withFrame: Decorator = (Story, context) =>
  context.args.frame === "desktop" ? (
    <div className="mx-auto max-w-[1280px] overflow-hidden rounded-xl border border-kumo-line">
      <div className="flex items-center gap-2 border-b border-kumo-line bg-kumo-tint px-4 py-2">
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="ml-3 flex-1 rounded-md bg-kumo-base px-3 py-1 text-xs text-kumo-subtle">
          http://cadmus.local/en/api-explorer/
        </span>
      </div>
      <div className="p-8">
        <Story />
      </div>
    </div>
  ) : (
    <div className="mx-auto max-w-[400px] rounded-[2.5rem] border-8 border-kumo-fill p-4">
      <Story />
    </div>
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
  decorators: [withFumadocs, withFrame, withFragment],
  parameters: {
    layout: "fullscreen",
    pageChrome: true,
    siteHeader: false,
  },
  render: ({ frame, fragment, ...props }) => (
    <ApiExplorer key={`${frame}-${fragment}`} api={props.api} />
  ),
  args: {
    frame: "desktop",
    fragment: "",
    api: apiWith({}),
  },
  argTypes: {
    frame: { control: "inline-radio", options: ["phone", "desktop"] },
    fragment: { control: "text" },
    api: { control: false },
  },
};

export default meta;
type Story = StoryObj<Args>;
type Play = NonNullable<Story["play"]>;

const phone = { frame: "phone" } as const;

function operationLink(
  canvasElement: HTMLElement,
  fragment: string,
): HTMLElement | undefined {
  return within(canvasElement)
    .getAllByRole("link")
    .find((link) => link.getAttribute("href") === `#${fragment}`);
}

async function findOperationLink(canvasElement: HTMLElement, fragment: string) {
  let found: HTMLElement | undefined;
  await waitFor(() => {
    found = operationLink(canvasElement, fragment);
    expect(found).toBeDefined();
  });
  return found!;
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
  expect(
    canvas
      .getAllByRole("link", { name: /Ping/ })
      .map((link) => link.getAttribute("href")),
  ).toContain(`#${PING_FRAGMENT}`);
  expect(
    canvas
      .getAllByRole("link", { name: /Get status/ })
      .map((link) => link.getAttribute("href")),
  ).toContain(`#${STATUS_FRAGMENT}`);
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
  args: { ...phone, ...Loading.args },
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
  args: { ...phone, ...LoadError.args },
  play: loadErrorPlay,
};

export const Overview: Story = {
  play: overviewPlay,
};
export const PhoneOverview: Story = {
  args: { ...phone, ...Overview.args },
  play: overviewPlay,
};

export const HostedOperation: Story = {
  args: {
    fragment: PING_FRAGMENT,
    api: apiWith({ isServedByDevice: async () => false }),
  },
  play: hostedOperationPlay,
};
export const PhoneHostedOperation: Story = {
  args: { ...phone, ...HostedOperation.args },
  play: hostedOperationPlay,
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
  args: { ...phone, ...CheckRunning.args },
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
  args: { ...phone, ...DeviceOperation.args, api: deviceApi() },
  play: deviceOperationPlay,
};
