import { remark } from "remark";
import remarkGfm from "remark-gfm";
import { cleanSearchText } from "./text.ts";

type MarkdownNode = {
  type: string;
  value?: string;
  alt?: string | null;
  children?: MarkdownNode[];
};

const parser = remark().use(remarkGfm);

function textOf(node: MarkdownNode): string {
  switch (node.type) {
    case "text":
    case "inlineCode":
    case "code":
      return node.value ?? "";
    case "image":
      return node.alt ?? "";
    case "table":
      return (node.children ?? [])
        .map(textOf)
        .filter((row) => row.length > 0)
        .join("\n");
    case "tableRow":
      return (node.children ?? [])
        .map(textOf)
        .filter((cell) => cell.length > 0)
        .join(" · ");
    case "list":
      return (node.children ?? [])
        .map(textOf)
        .filter((item) => item.length > 0)
        .join("\n");
    default:
      return (node.children ?? [])
        .map(textOf)
        .filter((part) => part.length > 0)
        .join(" ");
  }
}

export function extractMarkdownText(value: string): string {
  const tree = parser.parse(value) as unknown as MarkdownNode;
  return cleanSearchText(
    (tree.children ?? [])
      .map(textOf)
      .filter((part) => part.length > 0)
      .join("\n\n"),
  );
}
