import { devicesArgs, deployArgs, restartArgs } from "./argv.ts";
import { formatDevices, parseDevices } from "./devices.ts";
import { report, runInShell } from "./process.ts";
import {
  deployInputSchema,
  devicesInputSchema,
  restartInputSchema,
  toInputJsonSchema,
} from "./schemas.ts";
import type { JsonSchemaObject } from "./schemas.ts";

export type KoboToolName = "devices" | "deploy" | "restart";

export type KoboToolContext = {
  root: string;
  signal?: AbortSignal;
  progress?: (status: string) => void | Promise<void>;
};

export type KoboToolResult = { ok: boolean; text: string };

export type KoboTool = {
  name: KoboToolName;
  title: string;
  description: string;
  inputSchema: JsonSchemaObject;
  execute(input: unknown, context: KoboToolContext): Promise<KoboToolResult>;
};

const devicesInputSchemaJson = toInputJsonSchema(devicesInputSchema);
const deployInputSchemaJson = toInputJsonSchema(deployInputSchema);
const restartInputSchemaJson = toInputJsonSchema(restartInputSchema);

export const devicesTool: KoboTool = {
  name: "devices",
  title: "Kobo devices",
  description: [
    "List Cadmus devices on the local network with their addresses and metadata.",
    "Browses mDNS for two seconds by default; pass a longer timeout when a device is slow to answer.",
    "Prints the first address plus platform (kobo/emulator), build kind and version for each device.",
    "Use it to find the IP address to pass to deploy or restart.",
  ].join(" "),
  inputSchema: devicesInputSchemaJson,
  execute: async (input, context) => {
    const parsed = devicesInputSchema.parse(input);
    const result = await runInShell(
      context.root,
      ["cadmuscli", ...devicesArgs(parsed)],
      { signal: context.signal },
    );
    if (result.code === 0) {
      return {
        ok: true,
        text: formatDevices(parseDevices(result.stdout)),
      };
    }
    const body = result.output.trim();
    return {
      ok: false,
      text: `Listing devices failed (exit ${result.code})${body ? `:\n${body}` : "."}`,
    };
  },
};

export const deployTool: KoboTool = {
  name: "deploy",
  title: "Kobo deploy",
  description: [
    "Build Cadmus for Kobo (ARM), assemble the distribution and upload it to a Kobo over SSH.",
    "Use this to install the current working tree on a device.",
    "Always includes test,kobo so the binary matches the cadmus-tst install path.",
    "Pass extra Cargo features such as tracing; they are added on top of that pair.",
    "Set restart to relaunch Cadmus in the same call; otherwise the device keeps running the old binary until the restart tool is used.",
  ].join(" "),
  inputSchema: deployInputSchemaJson,
  execute: async (input, context) => {
    const parsed = deployInputSchema.parse(input);
    await context.progress?.(`deploying to ${parsed.ip ?? "the Kobo"}`);
    const result = await runInShell(
      context.root,
      ["cadmuscli", ...deployArgs(parsed)],
      { signal: context.signal },
    );
    if (result.code === 0) {
      return { ok: true, text: result.output.trim() };
    }
    return { ok: false, text: report("deploy", result) };
  },
};

export const restartTool: KoboTool = {
  name: "restart",
  title: "Kobo restart",
  description: [
    "Restart Cadmus on a Kobo over SSH.",
    "Sends SIGUSR1, which makes Cadmus write /tmp/restart and lets cadmus.sh relaunch it.",
    "Only signals a process whose cwd is the cadmus-tst install.",
    "Use this after a deploy to put the new build on screen.",
  ].join(" "),
  inputSchema: restartInputSchemaJson,
  execute: async (input, context) => {
    const parsed = restartInputSchema.parse(input);
    const result = await runInShell(
      context.root,
      ["cadmuscli", ...restartArgs(parsed)],
      { signal: context.signal },
    );
    if (result.code === 0) {
      return { ok: true, text: result.output.trim() };
    }
    return { ok: false, text: report("restart", result) };
  },
};

export const koboTools: readonly KoboTool[] = [
  devicesTool,
  deployTool,
  restartTool,
];
