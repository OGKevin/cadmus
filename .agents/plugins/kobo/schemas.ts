import { z } from "zod";

const HOST_PATTERN = /^[A-Za-z0-9._:%-]+$/;

export const hostSchema = z.string().regex(HOST_PATTERN, "invalid host");

const sshOptionsShape = {
  port: z
    .number()
    .int()
    .min(1)
    .max(65535)
    .optional()
    .describe("SSH port (default: ssh_config, else 22)"),
  user: z
    .string()
    .min(1)
    .optional()
    .describe("SSH user (default: ssh_config, else root)"),
  identity: z
    .string()
    .min(1)
    .optional()
    .describe(
      "Private key file, tried before ssh_config IdentityFile and the usual ~/.ssh keys",
    ),
  identitiesOnly: z
    .boolean()
    .optional()
    .describe(
      "Only use configured identity files and matching ssh-agent keys; never offer unrelated agent identities (IdentitiesOnly in ssh_config is not read)",
    ),
  knownHosts: z
    .string()
    .min(1)
    .optional()
    .describe(
      "known_hosts file (default: ssh_config UserKnownHostsFile, else ~/.ssh/known_hosts)",
    ),
  acceptNew: z
    .boolean()
    .optional()
    .describe(
      "Learn an unknown host key on first connect (trust on first use)",
    ),
  sshConfig: z
    .string()
    .min(1)
    .optional()
    .describe("ssh_config file (default ~/.ssh/config)"),
};

export const deployInputSchema = z
  .object({
    ip: hostSchema
      .optional()
      .describe(
        "IP address or ~/.ssh/config alias of the Kobo, for example 192.168.1.128. Defaults to the KOBO_IP environment variable.",
      ),
    features: z
      .string()
      .optional()
      .describe(
        "Extra Cargo features to add on top of test,kobo, for example tracing",
      ),
    restart: z
      .boolean()
      .optional()
      .describe("Restart Cadmus on the device after the upload"),
    ...sshOptionsShape,
  })
  .strict();

export const restartInputSchema = z
  .object({
    ip: hostSchema
      .optional()
      .describe(
        "IP address or ~/.ssh/config alias of the Kobo, for example 192.168.1.128. Defaults to the KOBO_IP environment variable.",
      ),
    ...sshOptionsShape,
  })
  .strict();

export const devicesInputSchema = z
  .object({
    timeout: z
      .number()
      .int()
      .positive()
      .max(60)
      .optional()
      .describe("Seconds to wait for mDNS replies, defaults to 2"),
  })
  .strict();

export type DeployInput = z.infer<typeof deployInputSchema>;
export type RestartInput = z.infer<typeof restartInputSchema>;
export type DevicesInput = z.infer<typeof devicesInputSchema>;

export type SshInput = {
  port?: number;
  user?: string;
  identity?: string;
  identitiesOnly?: boolean;
  knownHosts?: string;
  acceptNew?: boolean;
  sshConfig?: string;
};

export type JsonSchemaObject = {
  type: "object";
  properties: Record<string, Record<string, unknown>>;
  additionalProperties: false;
  required?: string[];
  [key: string]: unknown;
};

export function toInputJsonSchema(schema: z.ZodType): JsonSchemaObject {
  const jsonSchema = z.toJSONSchema(schema, { io: "input" }) as Record<
    string,
    unknown
  >;
  delete jsonSchema.$schema;
  return jsonSchema as JsonSchemaObject;
}
