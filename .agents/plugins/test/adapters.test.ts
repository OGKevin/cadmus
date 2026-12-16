import assert from "node:assert/strict";
import { chmodSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import type { ExtensionAPI } from "@oh-my-pi/pi-coding-agent";

import plugin from "../../../.opencode/plugins/cadmus.kobo/index.ts";
import cadmusKobo from "../../../.omp/extensions/cadmus.kobo/index.ts";
import { koboTools } from "../kobo/tools.ts";

type OpenCodeRegisteredTool = {
  name: string;
  description: string;
  input: Record<string, unknown>;
  options: { namespace: string; permission: string };
  execute: (input: unknown, context: unknown) => Promise<{ content: string }>;
};

type OmpToolResult = {
  content: { type: "text"; text: string }[];
  details: Record<string, never>;
  isError?: boolean;
};

type OmpToolDefinition = {
  name: string;
  label: string;
  description: string;
  parameters: Record<string, unknown>;
  execute: (
    toolCallId: string,
    params: unknown,
    signal: AbortSignal | undefined,
    onUpdate:
      | ((update: { content: { type: "text"; text: string }[] }) => void)
      | undefined,
    ctx: { cwd: string },
  ) => Promise<OmpToolResult>;
};

function writeStub(dir: string, name: string, body: string) {
  const path = join(dir, name);
  writeFileSync(path, `#!/bin/sh\n${body}\n`);
  chmodSync(path, 0o755);
  return path;
}

async function withPathAsync<T>(dir: string, fn: () => Promise<T>): Promise<T> {
  const previous = process.env.PATH;
  process.env.PATH = `${dir}:${previous ?? ""}`;
  try {
    return await fn();
  } finally {
    if (previous === undefined) delete process.env.PATH;
    else process.env.PATH = previous;
  }
}

function withDevenvRoot<T>(root: string, fn: () => Promise<T>): Promise<T> {
  return (async () => {
    const previous = process.env.DEVENV_ROOT;
    process.env.DEVENV_ROOT = root;
    try {
      return await fn();
    } finally {
      if (previous === undefined) delete process.env.DEVENV_ROOT;
      else process.env.DEVENV_ROOT = previous;
    }
  })();
}

function coreTool(name: string) {
  const tool = koboTools.find((candidate) => candidate.name === name);
  assert.ok(tool, `core tool ${name} is missing`);
  return tool;
}

async function loadOpenCodeTools(directory: string): Promise<{
  tools: OpenCodeRegisteredTool[];
  namespaces: { name: string; description: string }[];
}> {
  const tools: OpenCodeRegisteredTool[] = [];
  const namespaces: { name: string; description: string }[] = [];
  const context = {
    location: { directory },
    tool: {
      transform: async (
        callback: (editor: {
          namespace: (namespace: { name: string; description: string }) => void;
          add: (tool: OpenCodeRegisteredTool) => void;
        }) => void,
      ) => {
        callback({
          namespace: (namespace) => namespaces.push(namespace),
          add: (tool) => tools.push(tool),
        });
      },
    },
  };
  await plugin.setup(context as unknown as Parameters<typeof plugin.setup>[0]);
  return { tools, namespaces };
}

function loadOmpTools(): OmpToolDefinition[] {
  const tools: OmpToolDefinition[] = [];
  const pi = {
    registerTool: (tool: unknown) => tools.push(tool as OmpToolDefinition),
  };
  cadmusKobo(pi as unknown as ExtensionAPI);
  return tools;
}

function ompToolByName(tools: OmpToolDefinition[], name: string) {
  const tool = tools.find((candidate) => candidate.name === name);
  assert.ok(tool, `OMP tool ${name} is not registered`);
  return tool;
}

function openCodeToolByName(tools: OpenCodeRegisteredTool[], name: string) {
  const tool = tools.find((candidate) => candidate.name === name);
  assert.ok(tool, `OpenCode tool ${name} is not registered`);
  return tool;
}

test("the OpenCode adapter registers the cadmus.kobo namespace and tools", async () => {
  const { tools, namespaces } = await loadOpenCodeTools(process.cwd());
  assert.ok(
    namespaces.some((namespace) => namespace.name === "cadmus.kobo"),
    "missing cadmus.kobo namespace",
  );
  for (const name of ["devices", "deploy", "restart"]) {
    const tool = openCodeToolByName(tools, name);
    assert.equal(tool.options.namespace, "cadmus.kobo");
    assert.equal(tool.options.permission, `cadmus.kobo.${name}`);
    assert.deepEqual(tool.input, coreTool(name).inputSchema);
  }
});

test("the OpenCode adapter reports deploy failures as content", async () => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-opencode-"));
  const { tools } = await loadOpenCodeTools(root);
  const deploy = openCodeToolByName(tools, "deploy");
  const bin = join(root, "bin");
  mkdirSync(bin);
  writeStub(bin, "cadmuscli", 'echo "build exploded" >&2; exit 9');
  await withDevenvRoot(root, () =>
    withPathAsync(bin, async () => {
      const result = await deploy.execute(
        { ip: "192.168.1.128" },
        {
          signal: AbortSignal.timeout(5_000),
          progress: async (_update: { status: string }) => {},
        },
      );
      assert.equal(typeof result.content, "string");
      assert.match(result.content, /deploy: failed \(exit 9\)/);
      assert.match(result.content, /build exploded/);
    }),
  );
});

test("the OMP adapter registers kobo_* tools with core schemas", () => {
  const tools = loadOmpTools();
  assert.deepEqual(
    tools.map((tool) => tool.name),
    ["kobo_devices", "kobo_deploy", "kobo_restart"],
  );
  for (const name of ["devices", "deploy", "restart"]) {
    const tool = ompToolByName(tools, `kobo_${name}`);
    const core = coreTool(name);
    assert.equal(tool.label, core.title);
    assert.deepEqual(tool.parameters, core.inputSchema);
  }
});

test("the OMP adapter marks a failed kobo_restart as an error", async () => {
  const tool = ompToolByName(loadOmpTools(), "kobo_restart");
  const root = mkdtempSync(join(tmpdir(), "cadmus-omp-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  writeStub(
    bin,
    "cadmuscli",
    'echo "Cadmus is not running on 192.168.1.128." >&2; exit 1',
  );
  await withDevenvRoot(root, () =>
    withPathAsync(bin, async () => {
      const result = await tool.execute(
        "call-1",
        { ip: "192.168.1.128" },
        undefined,
        undefined,
        { cwd: root },
      );
      assert.equal(result.isError, true);
      assert.match(result.content[0]?.text ?? "", /restart: failed \(exit 1\)/);
    }),
  );
});

test("the OMP adapter reports a successful kobo_restart as non-error", async () => {
  const tool = ompToolByName(loadOmpTools(), "kobo_restart");
  const root = mkdtempSync(join(tmpdir(), "cadmus-omp-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  writeStub(bin, "cadmuscli", 'echo "restarted"');
  await withDevenvRoot(root, () =>
    withPathAsync(bin, async () => {
      const result = await tool.execute(
        "call-1",
        { ip: "192.168.1.128" },
        undefined,
        undefined,
        { cwd: root },
      );
      assert.equal(result.isError, false);
      assert.match(result.content[0]?.text ?? "", /restarted/);
    }),
  );
});

test("the OMP adapter forwards deploy progress through onUpdate", async () => {
  const tool = ompToolByName(loadOmpTools(), "kobo_deploy");
  const root = mkdtempSync(join(tmpdir(), "cadmus-omp-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  writeStub(bin, "cadmuscli", 'echo "Uploaded 1 file"');
  const updates: { content: { type: "text"; text: string }[] }[] = [];
  await withDevenvRoot(root, () =>
    withPathAsync(bin, async () => {
      const result = await tool.execute(
        "call-1",
        { ip: "192.168.1.128" },
        undefined,
        (update) => updates.push(update),
        { cwd: root },
      );
      assert.equal(result.isError, false);
      assert.ok(updates.length >= 1, "no progress updates");
      const update = updates[0];
      assert.equal(update?.content[0]?.type, "text");
      assert.match(
        update?.content[0]?.text ?? "",
        /deploying to 192\.168\.1\.128/,
      );
      assert.doesNotMatch(update?.content[0]?.text ?? "", /undefined/);
    }),
  );
});

test("the OMP adapter rejects extra input keys", async () => {
  const tool = ompToolByName(loadOmpTools(), "kobo_deploy");
  const root = mkdtempSync(join(tmpdir(), "cadmus-omp-"));
  await assert.rejects(
    () =>
      tool.execute(
        "call-1",
        { ip: "192.168.1.128", extra: true },
        undefined,
        undefined,
        { cwd: root },
      ),
    /unrecognized key/i,
  );
});
