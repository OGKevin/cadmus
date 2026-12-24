import { spawn } from "node:child_process";
import { existsSync, realpathSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const FALLBACK_BIN_DIRS = [
  "/run/current-system/sw/bin",
  join(homedir(), ".nix-profile", "bin"),
  ...(process.env.DEVENV_STATE ? [join(process.env.DEVENV_STATE, "bin")] : []),
  "/usr/local/bin",
  "/usr/bin",
  "/bin",
];

export type RunResult = { code: number; stdout: string; output: string };

function pathDirs() {
  const inherited = (process.env.PATH ?? "").split(":").filter(Boolean);
  return [...new Set([...inherited, ...FALLBACK_BIN_DIRS])];
}

export function resolveBin(name: string) {
  for (const dir of pathDirs()) {
    const candidate = join(dir, name);
    if (existsSync(candidate)) return candidate;
  }
  return name;
}

export function run(
  command: string,
  args: string[],
  options: { cwd?: string; signal?: AbortSignal } = {},
): Promise<RunResult> {
  return new Promise((resolve, reject) => {
    if (options.signal?.aborted) {
      reject(
        options.signal.reason ??
          new DOMException("This operation was aborted", "AbortError"),
      );
      return;
    }
    const child = spawn(command, args, {
      cwd: options.cwd,
      env: { ...process.env, PATH: pathDirs().join(":") },
      signal: options.signal,
      stdio: ["ignore", "pipe", "pipe"],
    });
    let stdout = "";
    let output = "";
    child.stdout.on("data", (chunk) => {
      stdout += chunk;
      output += chunk;
    });
    child.stderr.on("data", (chunk) => (output += chunk));
    child.on("error", reject);
    child.on("close", (code) => resolve({ code: code ?? -1, stdout, output }));
  });
}

function samePath(left: string, right: string) {
  try {
    return realpathSync(left) === realpathSync(right);
  } catch {
    return false;
  }
}

function insideDevenv(root: string) {
  const devRoot = process.env.DEVENV_ROOT;
  if (!devRoot) return false;
  return samePath(devRoot, root);
}

export async function runInShell(
  root: string,
  args: string[],
  options: { signal?: AbortSignal } = {},
): Promise<RunResult> {
  const [command, ...rest] = args;
  if (!command) throw new Error("no command to run");
  if (insideDevenv(root)) {
    const resolved = resolveBin(command);
    if (resolved !== command) {
      return run(resolved, rest, { cwd: root, ...options });
    }
  }
  return run(
    resolveBin("devenv"),
    ["--profile", "slim", "shell", "--", ...args],
    {
      cwd: root,
      ...options,
    },
  );
}

export function report(name: string, result: RunResult) {
  const status = result.code === 0 ? "ok" : `failed (exit ${result.code})`;
  if (result.code === 0) return `${name}: ${status}`;
  const body = result.output.trim();
  return body ? `${name}: ${status}\n${body}` : `${name}: ${status}`;
}
