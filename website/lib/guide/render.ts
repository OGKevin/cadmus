import type { Root as HastRoot } from "hast";
import { rehypeCode, remarkHeading } from "fumadocs-core/mdx-plugins";
import { toJsx } from "fumadocs-core/utils/hast-to-jsx";
import { remark } from "remark";
import remarkGfm from "remark-gfm";
import remarkRehype from "remark-rehype";
import { VFile } from "vfile";
import { getGuideComponents, type CalloutLabels } from "@/components/guide/mdx";
import type { LinkRewriteOptions } from "./markdown.ts";
import {
  createBlocksParser,
  rehypeMermaid,
  rehypeRawAsText,
  rehypeRewriteDocLinks,
  remarkCallouts,
  remarkFlattenHeadingLinks,
  remarkHtmlElements,
} from "./remark.ts";

export async function renderGuidePage(
  body: string,
  sourcePath: string,
  options: LinkRewriteOptions,
  labels?: CalloutLabels,
) {
  const parseBlocks = createBlocksParser();
  const file = new VFile({ value: body, path: sourcePath });
  const processor = remark()
    .use(remarkGfm)
    .use(remarkHtmlElements, parseBlocks)
    .use(remarkCallouts)
    .use(remarkFlattenHeadingLinks)
    .use(remarkHeading)
    .use(remarkRehype, { allowDangerousHtml: true })
    .use(rehypeRawAsText)
    .use(rehypeMermaid)
    .use(rehypeRewriteDocLinks, options)
    .use(rehypeCode, { fallbackLanguage: "plaintext" });

  const hast = (await processor.run(
    processor.parse(file),
    file,
  )) as unknown as HastRoot;

  return toJsx(hast, { components: getGuideComponents(labels) });
}
