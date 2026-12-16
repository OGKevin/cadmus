import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import { RootProvider } from "fumadocs-ui/provider/next";
import type { ComponentProps } from "react";
import "../../app/(explorer)/[locale]/explorer.css";
import { ApiExplorer, type ApiExplorerApi } from "./index";
import type { OpenAPISpec } from "./navigation";

type Frame = "phone" | "desktop";
type Args = ComponentProps<typeof ApiExplorer> & {
  frame: Frame;
  fragment: string;
};

const PING_FRAGMENT = "post-cadmus-api-internal-v1-placeholder-ping";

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

const withFragment: Decorator = (Story, context) => {
  const fragment =
    typeof context.args.fragment === "string" ? context.args.fragment : "";
  const next = fragment ? `#${fragment}` : "";
  if (typeof window !== "undefined" && window.location.hash !== next) {
    window.location.hash = fragment;
    window.dispatchEvent(new HashChangeEvent("hashchange"));
  }
  return <Story />;
};

const meta: Meta<Args> = {
  title: "Components/ApiExplorer",
  component: ApiExplorer,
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
    frame: "phone",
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

const desktop = { frame: "desktop" } as const;

export const Loading: Story = {
  args: {
    api: apiWith({
      loadSpec: () => new Promise<OpenAPISpec>(() => undefined),
    }),
  },
};
export const DesktopLoading: Story = {
  args: { ...desktop, ...Loading.args },
};

export const LoadError: Story = {
  args: {
    api: apiWith({
      loadSpec: async () => {
        throw new Error("Could not load the API document.");
      },
    }),
  },
};
export const DesktopLoadError: Story = {
  args: { ...desktop, ...LoadError.args },
};

export const Overview: Story = {};
export const DesktopOverview: Story = {
  args: { ...desktop, ...Overview.args },
};

export const HostedOperation: Story = {
  args: {
    fragment: PING_FRAGMENT,
    api: apiWith({ isServedByDevice: async () => false }),
  },
};
export const DesktopHostedOperation: Story = {
  args: { ...desktop, ...HostedOperation.args },
};

export const CheckRunning: Story = {
  args: {
    fragment: PING_FRAGMENT,
    api: apiWith({
      isServedByDevice: () => new Promise<boolean>(() => undefined),
    }),
  },
};
export const DesktopCheckRunning: Story = {
  args: { ...desktop, ...CheckRunning.args },
};

export const DeviceOperation: Story = {
  args: {
    fragment: PING_FRAGMENT,
    api: apiWith({ isServedByDevice: async () => true }),
  },
};
export const DesktopDeviceOperation: Story = {
  args: { ...desktop, ...DeviceOperation.args },
};
