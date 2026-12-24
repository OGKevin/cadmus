# Agent plugins

The shared core in `kobo/` (`schemas`, `argv`, `process`, `devices`, `tools`) is
host-neutral and owns validation, argv construction, and output formatting. It
registers the Kobo tools for working over SSH. It is a thin argv wrapper:
`deploy` and `restart` shell out to `cadmuscli kobo`, and `devices` runs
`cadmuscli list-devices`. Keep SSH, rsync, build, and restart logic in
`xtask/src/tasks/kobo/`, not here.

Adapters stay thin:

- The OpenCode adapter in `.opencode/plugins/cadmus.kobo/` registers
  `cadmus.kobo.devices`, `cadmus.kobo.deploy`, and `cadmus.kobo.restart`.
- The OMP extension in `.omp/extensions/cadmus.kobo/` (auto-discovered from the
  project `.omp/extensions`) registers `kobo_devices`, `kobo_deploy`, and
  `kobo_restart`. It is typed against the upstream `@oh-my-pi/pi-coding-agent`
  types (a pinned devDependency, mapped in `tsconfig.json` `paths`), so an
  upstream API change fails `typecheck`. Failures surface as `isError` results
  in OMP, while OpenCode returns them as content text.

Tool behavior:

- `devices` runs `cadmuscli list-devices --json`, which browses mDNS and lists
  each device's address with its platform, build kind, and version, so the
  address the other tools need is discoverable.
- `deploy` runs `cadmuscli kobo deploy [--ip <host>]`, which builds the pinned
  `test,kobo` feature set (plus optional extras such as `tracing`), assembles
  `dist/`, and syncs it with rsync to `/mnt/onboard/.adds/cadmus-tst`. Set
  `restart: true` to append `--restart` and relaunch Cadmus in the same call.
- `restart` runs `cadmuscli kobo restart [--ip <host>]`, which sends `SIGUSR1`
  to the Cadmus process whose cwd is that install so `cadmus.sh` relaunches it.

The deploy and restart tools accept the SSH passthroughs `port`, `user`,
`identity`, `identitiesOnly`, `knownHosts`, `acceptNew`, and `sshConfig`; the
CLI resolves them on top of `~/.ssh/config`, and `IdentitiesOnly` in
`ssh_config` is not read unless `identitiesOnly` is passed. `ip` is optional:
when omitted, `cadmuscli` falls back to the `KOBO_IP` environment variable (set
it in `devenv.local.nix`). `KOBO_PASSWORD` is inherited from the environment and
is never passed as an argument. All three tools are already in the tool
catalog, so there is nothing to load by hand.

Parse `execute` input with Zod (`.strict()`). Do not rely on the JSON schema
alone. Host names use `hostSchema` in `kobo/schemas.ts`. Input JSON Schemas are
generated from the Zod schemas with `toInputJsonSchema`; add new fields only in
Zod with `.describe()`.

## Checks

`devenv` runs the `.agents/plugins/package.json` scripts with Bun as
`cadmus-agent-plugins-check`: `bun run typecheck` (Bun's type checker),
`bun run test` (`bun test`), and `bun run format` (Biome from the root install).
