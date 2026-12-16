import type { Plugin } from "@opencode/plugin";
import type { Info } from "@opencode/plugin/promise/tool";
import { koboTools } from "../../../.agents/plugins/kobo/tools.ts";

const plugin: Plugin.Plugin = {
  id: "cadmus.kobo",
  async setup(ctx) {
    await ctx.tool.transform((editor) => {
      editor.namespace({
        name: "cadmus.kobo",
        description:
          "Build, deploy and restart Cadmus on a Kobo device over SSH",
      });
      for (const tool of koboTools) {
        editor.add({
          name: tool.name,
          description: tool.description,
          input: tool.inputSchema as Info["input"],
          options: {
            namespace: "cadmus.kobo",
            permission: `cadmus.kobo.${tool.name}`,
          },
          execute: async (input, context) => {
            const result = await tool.execute(input, {
              root: ctx.location.directory,
              signal: context.signal,
              progress: (status) => context.progress({ status }),
            });
            return { content: result.text };
          },
        });
      }
    });
  },
};

export default plugin;
