import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { deployArgs, devicesArgs, restartArgs } from "../kobo/argv.ts";
import { formatDevices, parseDevices } from "../kobo/devices.ts";
import { resolveBin, run } from "../kobo/process.ts";
import {
  deployInputSchema,
  hostSchema,
  restartInputSchema,
} from "../kobo/schemas.ts";
import {
  deployTool,
  devicesTool,
  koboTools,
  restartTool,
} from "../kobo/tools.ts";

function toolContext(root: string, signal = AbortSignal.timeout(5_000)) {
  return {
    root,
    signal,
    progress: async (_status: string) => {},
  };
}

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
    process.env.PATH = previous;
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

function withStubLog<T>(log: string, fn: () => Promise<T>): Promise<T> {
  return (async () => {
    const previous = process.env.STUB_LOG;
    process.env.STUB_LOG = log;
    try {
      return await fn();
    } finally {
      if (previous === undefined) delete process.env.STUB_LOG;
      else process.env.STUB_LOG = previous;
    }
  })();
}

function toolByName(name: string) {
  const tool = koboTools.find((candidate) => candidate.name === name);
  assert.ok(tool, `tool ${name} is not registered`);
  return tool;
}

test("registers the deploy, devices and restart tools", () => {
  assert.deepEqual(
    koboTools.map((tool) => tool.name),
    ["devices", "deploy", "restart"],
  );
  assert.equal(toolByName("deploy").name, "deploy");
  assert.equal(toolByName("devices").name, "devices");
  assert.equal(toolByName("restart").name, "restart");
});

test("the device address is optional and extra fields are rejected", async () => {
  const dir = mkdtempSync(join(tmpdir(), "cadmus-kobo-"));
  writeStub(dir, "cadmuscli", "exit 99");
  assert.doesNotThrow(() => deployInputSchema.parse({}));
  assert.doesNotThrow(() => restartInputSchema.parse({}));
  await withPathAsync(dir, async () => {
    for (const name of ["deploy", "restart"]) {
      const tool = toolByName(name);
      await assert.rejects(
        () =>
          tool.execute({ ip: "192.168.1.128", extra: true }, toolContext(dir)),
        /unrecognized key/i,
      );
    }
  });
});

test("tool schemas are strict JSON objects with descriptions", () => {
  for (const tool of koboTools) {
    const schema = tool.inputSchema;
    assert.equal(schema.type, "object");
    assert.equal(schema.additionalProperties, false);
    assert.equal("$schema" in schema, false);
    assert.ok(
      schema.required === undefined || schema.required.length === 0,
      `${tool.name} has non-empty required fields`,
    );
    for (const [key, property] of Object.entries(schema.properties)) {
      assert.equal(
        typeof property.description,
        "string",
        `${tool.name}.${key} is missing a description`,
      );
      assert.ok(
        (property.description as string).length > 0,
        `${tool.name}.${key} has an empty description`,
      );
    }
    if ("ip" in schema.properties) {
      const ip = schema.properties.ip;
      assert.equal(
        typeof ip.pattern,
        "string",
        `${tool.name}.ip is missing a pattern`,
      );
      assert.ok((ip.pattern as string).length > 0);
    }
  }

  assert.deepEqual(
    Object.keys(toolByName("deploy").inputSchema.properties),
    Object.keys(deployInputSchema.shape),
  );
  assert.deepEqual(
    Object.keys(toolByName("restart").inputSchema.properties),
    Object.keys(restartInputSchema.shape),
  );
});

test("deploy argv is minimal without optional flags", () => {
  assert.deepEqual(deployArgs({}), ["kobo", "deploy"]);
  assert.deepEqual(deployArgs({ ip: "192.168.1.128" }), [
    "kobo",
    "deploy",
    "--ip",
    "192.168.1.128",
  ]);
  assert.deepEqual(
    deployArgs({ identitiesOnly: false, acceptNew: false, restart: false }),
    ["kobo", "deploy"],
  );
});

test("deploy argv forwards features, restart, and ssh options", () => {
  assert.deepEqual(
    deployArgs({
      ip: "kobo.local",
      features: "tracing",
      restart: true,
      port: 2222,
      user: "root",
      identity: "/keys/id_ed25519",
      identitiesOnly: true,
      knownHosts: "/tmp/known_hosts",
      acceptNew: true,
      sshConfig: "/tmp/ssh_config",
    }),
    [
      "kobo",
      "deploy",
      "--ip",
      "kobo.local",
      "--features",
      "tracing",
      "--restart",
      "--port",
      "2222",
      "--user",
      "root",
      "--identity",
      "/keys/id_ed25519",
      "--identities-only",
      "--known-hosts",
      "/tmp/known_hosts",
      "--accept-new",
      "--ssh-config",
      "/tmp/ssh_config",
    ],
  );
});

test("restart argv forwards ssh options", () => {
  assert.deepEqual(restartArgs({}), ["kobo", "restart"]);
  assert.deepEqual(restartArgs({ ip: "192.168.1.128" }), [
    "kobo",
    "restart",
    "--ip",
    "192.168.1.128",
  ]);
  assert.deepEqual(restartArgs({ port: 2222 }), [
    "kobo",
    "restart",
    "--port",
    "2222",
  ]);
  assert.deepEqual(restartArgs({ ip: "192.168.1.128", port: 2222 }), [
    "kobo",
    "restart",
    "--ip",
    "192.168.1.128",
    "--port",
    "2222",
  ]);
  assert.deepEqual(restartArgs({ ip: "192.168.1.128", acceptNew: true }), [
    "kobo",
    "restart",
    "--ip",
    "192.168.1.128",
    "--accept-new",
  ]);
  assert.deepEqual(restartArgs({ ip: "192.168.1.128", identitiesOnly: true }), [
    "kobo",
    "restart",
    "--ip",
    "192.168.1.128",
    "--identities-only",
  ]);
  assert.deepEqual(
    restartArgs({ ip: "192.168.1.128", identitiesOnly: false }),
    ["kobo", "restart", "--ip", "192.168.1.128"],
  );
});

test("devices argv is json with an optional timeout", () => {
  assert.deepEqual(devicesArgs({}), ["list-devices", "--json"]);
  assert.deepEqual(devicesArgs({ timeout: 5 }), [
    "list-devices",
    "--json",
    "--timeout",
    "5",
  ]);
});

test("schemas accept the documented fields and reject unknown ones", () => {
  assert.doesNotThrow(() =>
    deployInputSchema.parse({
      ip: "kobo.local",
      features: "tracing",
      restart: true,
      port: 2222,
      user: "root",
      identity: "/keys/id_ed25519",
      identitiesOnly: true,
      knownHosts: "/tmp/known_hosts",
      acceptNew: true,
      sshConfig: "/tmp/ssh_config",
    }),
  );
  assert.doesNotThrow(() =>
    restartInputSchema.parse({ ip: "kobo.local", acceptNew: true }),
  );
  assert.doesNotThrow(() =>
    restartInputSchema.parse({ ip: "kobo.local", identitiesOnly: false }),
  );
  assert.throws(
    () => restartInputSchema.parse({ ip: "kobo.local", features: "tracing" }),
    /unrecognized key/i,
  );
});

test("host names reject shell metacharacters", () => {
  assert.doesNotThrow(() => hostSchema.parse("192.168.1.128"));
  assert.doesNotThrow(() => hostSchema.parse("kobo.local"));
  assert.doesNotThrow(() => hostSchema.parse("fe80::1%wlan0"));
  assert.throws(() => hostSchema.parse("$(reboot)"));
  assert.throws(() => hostSchema.parse("kobo; reboot"));
});

test("the deploy tool runs cadmuscli kobo deploy", async () => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-deploy-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  const log = join(root, "argv.log");
  writeStub(
    bin,
    "cadmuscli",
    'printf "%s\\n" "$@" >> "$STUB_LOG"; echo "Uploaded 7 files"',
  );
  await withDevenvRoot(root, () =>
    withStubLog(log, () =>
      withPathAsync(bin, async () => {
        const result = await deployTool.execute(
          { ip: "192.168.1.128", features: "trac ing", restart: true },
          toolContext(root),
        );
        assert.equal(result.ok, true);
        assert.match(result.text, /Uploaded 7 files/);
        const argv = execFileSync("cat", [log], { encoding: "utf8" })
          .trim()
          .split("\n");
        assert.deepEqual(argv, [
          "kobo",
          "deploy",
          "--ip",
          "192.168.1.128",
          "--features",
          "trac ing",
          "--restart",
        ]);
      }),
    ),
  );
});

test("the deploy tool omits --ip and reports a sane status without one", async () => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-deploy-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  const log = join(root, "argv.log");
  writeStub(
    bin,
    "cadmuscli",
    'printf "%s\\n" "$@" >> "$STUB_LOG"; echo "Uploaded 1 file"',
  );
  const statuses: string[] = [];
  const context = {
    root,
    signal: AbortSignal.timeout(5_000),
    progress: async (status: string) => {
      statuses.push(status);
    },
  };
  await withDevenvRoot(root, () =>
    withStubLog(log, () =>
      withPathAsync(bin, async () => {
        const result = await deployTool.execute({}, context);
        assert.equal(result.ok, true);
        assert.match(result.text, /Uploaded 1 file/);
        const argv = execFileSync("cat", [log], { encoding: "utf8" })
          .trim()
          .split("\n");
        assert.deepEqual(argv, ["kobo", "deploy"]);
        assert.equal(statuses.length, 1);
        assert.doesNotMatch(statuses[0] ?? "", /undefined/);
      }),
    ),
  );
});

test("the deploy tool surfaces failures", async () => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-deploy-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  writeStub(bin, "cadmuscli", 'echo "build exploded" >&2; exit 9');
  await withDevenvRoot(root, () =>
    withPathAsync(bin, async () => {
      const result = await deployTool.execute(
        { ip: "192.168.1.128" },
        toolContext(root),
      );
      assert.equal(result.ok, false);
      assert.match(result.text, /deploy: failed \(exit 9\)/);
      assert.match(result.text, /build exploded/);
    }),
  );
});

test("the restart tool runs cadmuscli kobo restart", async () => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-restart-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  const log = join(root, "argv.log");
  writeStub(
    bin,
    "cadmuscli",
    'printf "%s\\n" "$@" >> "$STUB_LOG"; echo "Restart on 192.168.1.128:"',
  );
  await withDevenvRoot(root, () =>
    withStubLog(log, () =>
      withPathAsync(bin, async () => {
        const result = await restartTool.execute(
          { ip: "192.168.1.128", acceptNew: true },
          toolContext(root),
        );
        assert.equal(result.ok, true);
        assert.match(result.text, /Restart on 192\.168\.1\.128/);
        const argv = execFileSync("cat", [log], { encoding: "utf8" })
          .trim()
          .split("\n");
        assert.deepEqual(argv, [
          "kobo",
          "restart",
          "--ip",
          "192.168.1.128",
          "--accept-new",
        ]);
      }),
    ),
  );
});

test("the restart tool surfaces failures", async () => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-restart-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  writeStub(
    bin,
    "cadmuscli",
    'echo "Cadmus is not running on 192.168.1.128." >&2; exit 1',
  );
  await withDevenvRoot(root, () =>
    withPathAsync(bin, async () => {
      const result = await restartTool.execute(
        { ip: "192.168.1.128" },
        toolContext(root),
      );
      assert.equal(result.ok, false);
      assert.match(result.text, /restart: failed \(exit 1\)/);
      assert.match(result.text, /not running/);
    }),
  );
});

test("the devices tool takes an optional timeout and no required field", () => {
  const schema = devicesTool.inputSchema;
  assert.equal(typeof schema.properties.timeout, "object");
  assert.ok(
    schema.required === undefined || schema.required.length === 0,
    "devices has required fields",
  );
  assert.equal(schema.additionalProperties, false);
});

test("the devices tool lists address and metadata from list-devices --json", async () => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-devices-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  writeStub(
    bin,
    "cadmuscli",
    `echo '[{"hostname":"cadmus.local","addresses":["192.168.1.128"],"version":"v0.12.0","kind":"test","platform":"kobo"}]'`,
  );
  await withDevenvRoot(root, () =>
    withPathAsync(bin, async () => {
      const result = await devicesTool.execute(
        { timeout: 5 },
        toolContext(root),
      );
      assert.equal(result.ok, true);
      assert.match(result.text, /192\.168\.1\.128 \(kobo, test, v0\.12\.0\)/);
      assert.match(result.text, /cadmus\.local/);
    }),
  );
});

test("the devices tool ignores stderr noise around the JSON", async () => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-devices-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  writeStub(
    bin,
    "cadmuscli",
    `echo 'warning: slow mDNS' >&2\necho '[{"hostname":"cadmus.local","addresses":["10.0.0.5"]}]'\necho 'done' >&2`,
  );
  await withDevenvRoot(root, () =>
    withPathAsync(bin, async () => {
      const result = await devicesTool.execute({}, toolContext(root));
      assert.equal(result.ok, true);
      assert.match(result.text, /10\.0\.0\.5/);
      assert.doesNotMatch(result.text, /warning/);
    }),
  );
});

test("the devices tool surfaces failures", async () => {
  const root = mkdtempSync(join(tmpdir(), "cadmus-devices-"));
  const bin = join(root, "bin");
  mkdirSync(bin);
  writeStub(bin, "cadmuscli", 'echo "mdns broke" >&2; exit 7');
  await withDevenvRoot(root, () =>
    withPathAsync(bin, async () => {
      const result = await devicesTool.execute({}, toolContext(root));
      assert.equal(result.ok, false);
      assert.match(result.text, /Listing devices failed \(exit 7\)/);
      assert.match(result.text, /mdns broke/);
    }),
  );
});

test("parseDevices rejects output that is not a device array", () => {
  assert.deepEqual(parseDevices("[]"), []);
  assert.throws(() => parseDevices("{}"), /did not return an array/);
  assert.throws(() => parseDevices('[{"hostname":"x"}]'), /without hostname/);
});

test("formatDevices says so when nothing answered", () => {
  assert.equal(formatDevices([]), "No Cadmus devices found on the network.");
});

test("parseDevices skips a devenv banner printed before the JSON array", () => {
  const banner = "Cadmus development environment\n[info] loading shell\n";
  assert.deepEqual(
    parseDevices(
      `${banner}[{"hostname":"cadmus.local","addresses":["10.0.0.5"]}]\n`,
    ),
    [{ hostname: "cadmus.local", addresses: ["10.0.0.5"] }],
  );
  assert.deepEqual(parseDevices(`${banner}[]\n`), []);
  assert.throws(() => parseDevices(banner), /JSON/);
});

test("child processes keep the fallback bin dirs on PATH", async () => {
  const previous = process.env.PATH;
  process.env.PATH = "";
  try {
    const result = await run(resolveBin("sh"), ["-c", 'printf %s "$PATH"']);
    assert.equal(result.code, 0);
    for (const dir of result.output.split(":")) {
      assert.ok(dir.length > 0, "PATH has an empty entry");
    }
    assert.ok(
      result.output.includes("/run/current-system/sw/bin") ||
        result.output.includes("/usr/bin"),
      `fallback dirs missing from PATH: ${result.output}`,
    );
  } finally {
    if (previous === undefined) delete process.env.PATH;
    else process.env.PATH = previous;
  }
});

test("an already-aborted signal never starts a command", async () => {
  const dir = mkdtempSync(join(tmpdir(), "cadmus-kobo-"));
  const marker = join(dir, "started");
  const bin = writeStub(dir, "mark-started", `touch "${marker}"`);
  const controller = new AbortController();
  controller.abort();
  await assert.rejects(
    () => run(bin, [], { signal: controller.signal }),
    (error: Error) => error.name === "AbortError",
  );
  assert.equal(existsSync(marker), false);
});
