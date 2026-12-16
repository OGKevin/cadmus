/** One Cadmus presence record as printed by `cadmuscli list-devices --json`. */
export type Device = {
  hostname: string;
  addresses: string[];
  version?: string;
  kind?: string;
  platform?: string;
};

/**
 * Parses `cadmuscli list-devices --json`.
 *
 * The command prints an array; an empty network prints `[]`. Outside devenv
 * the command runs through `devenv shell`, which prints its banner on stdout
 * first, so the document starts at the first line beginning with `[`.
 * Anything else is a bug in the caller or a broken build, so fail loudly
 * instead of returning half a device list.
 */
export function parseDevices(output: string): Device[] {
  const start = output.search(/^\[\s*[\]{]/m);
  const body = start === -1 ? output : output.slice(start);
  const parsed: unknown = JSON.parse(body);
  if (!Array.isArray(parsed))
    throw new Error("list-devices did not return an array");
  return parsed.map((entry) => {
    if (typeof entry !== "object" || entry === null) {
      throw new Error("list-devices returned a non-object device");
    }
    const { hostname, addresses } = entry as Partial<Device>;
    if (typeof hostname !== "string" || !Array.isArray(addresses)) {
      throw new Error(
        "list-devices returned a device without hostname or addresses",
      );
    }
    return entry as Device;
  });
}

/** One device per line: address, hostname, then the metadata that is present. */
export function formatDevices(devices: Device[]): string {
  if (devices.length === 0) return "No Cadmus devices found on the network.";
  return devices
    .map((device) => {
      const address = device.addresses[0] ?? "(no address)";
      const meta = [device.platform, device.kind, device.version].filter(
        (field): field is string => typeof field === "string",
      );
      const suffix = meta.length > 0 ? ` (${meta.join(", ")})` : "";
      return `${address}${suffix}\n  ${device.hostname}`;
    })
    .join("\n");
}
