import type {
  DeployInput,
  DevicesInput,
  RestartInput,
  SshInput,
} from "./schemas.ts";

/**
 * SSH flags forwarded to `cadmuscli kobo` for both subcommands.
 *
 * The CLI applies them on top of `~/.ssh/config` and its own defaults, so the
 * plugin never reads an ssh config itself.
 */
export function sshFlags(input: SshInput): string[] {
  const flags: string[] = [];
  if (input.port !== undefined) flags.push("--port", String(input.port));
  if (input.user !== undefined) flags.push("--user", input.user);
  if (input.identity !== undefined) flags.push("--identity", input.identity);
  if (input.identitiesOnly === true) flags.push("--identities-only");
  if (input.knownHosts !== undefined) {
    flags.push("--known-hosts", input.knownHosts);
  }
  if (input.acceptNew === true) flags.push("--accept-new");
  if (input.sshConfig !== undefined)
    flags.push("--ssh-config", input.sshConfig);
  return flags;
}

/** Arguments for `cadmuscli kobo deploy`. */
export function deployArgs(input: DeployInput): string[] {
  const args = ["kobo", "deploy"];
  if (input.ip !== undefined) args.push("--ip", input.ip);
  if (input.features !== undefined) args.push("--features", input.features);
  if (input.restart === true) args.push("--restart");
  args.push(...sshFlags(input));
  return args;
}

/** Arguments for `cadmuscli kobo restart`. */
export function restartArgs(input: RestartInput): string[] {
  const args = ["kobo", "restart"];
  if (input.ip !== undefined) args.push("--ip", input.ip);
  args.push(...sshFlags(input));
  return args;
}

/** Arguments for `cadmuscli list-devices`. */
export function devicesArgs(input: DevicesInput): string[] {
  const args = ["list-devices", "--json"];
  if (input.timeout !== undefined)
    args.push("--timeout", String(input.timeout));
  return args;
}
