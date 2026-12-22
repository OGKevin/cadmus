"use client";

import type { Root as HastRoot } from "hast";
import type { ComponentPropsWithoutRef } from "react";
import { useMemo } from "react";
import { toJsx } from "fumadocs-core/utils/hast-to-jsx";
import defaultMdxComponents from "fumadocs-ui/mdx";
import { remark } from "remark";
import remarkGfm from "remark-gfm";
import remarkRehype from "remark-rehype";

const processor = remark().use(remarkGfm).use(remarkRehype);

const components = {
  ...defaultMdxComponents,
  a: (props: ComponentPropsWithoutRef<"a">) => <a {...props} />,
};

/** Renders API description Markdown, including inline code. */
export function ApiMarkdown({ md }: { md: string }) {
  const content = useMemo(
    () =>
      toJsx(processor.runSync(processor.parse(md)) as unknown as HastRoot, {
        components,
      }),
    [md],
  );

  return <>{content}</>;
}
