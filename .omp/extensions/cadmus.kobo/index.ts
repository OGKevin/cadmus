import type { ExtensionAPI } from "@oh-my-pi/pi-coding-agent";
import { koboTools } from "../../../.agents/plugins/kobo/tools.ts";

/**
 * Registers the kobo_devices, kobo_deploy and kobo_restart tools for OMP.
 * Tool logic lives in .agents/plugins/kobo/.
 */
export default function cadmusKobo(pi: ExtensionAPI): void {
  for (const tool of koboTools) {
    pi.registerTool({
      name: `kobo_${tool.name}`,
      label: tool.title,
      description: tool.description,
      parameters: tool.inputSchema,
      execute: async (_toolCallId, params, signal, onUpdate, ctx) => {
        const result = await tool.execute(params, {
          root: ctx.cwd,
          signal,
          progress: (status) =>
            onUpdate?.({ content: [{ type: "text", text: status }] }),
        });
        return {
          content: [{ type: "text", text: result.text }],
          details: {},
          isError: !result.ok,
        };
      },
    });
  }
}
