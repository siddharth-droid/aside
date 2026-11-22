type Node = {
  type: string;
  tagName?: string;
  value?: string;
  properties?: Record<string, unknown>;
  children?: Node[];
};

const TOKEN = /\n|[^\S\n]+|[^\s]+[^\S\n]*/g;

function wrap(node: Node) {
  if (!node.children) return;
  node.children = node.children.flatMap((child): Node[] => {
    if (child.type === "text" && child.value) {
      return (child.value.match(TOKEN) ?? []).map((part) =>
        /^\s+$/.test(part)
          ? { type: "text", value: part }
          : { type: "element", tagName: "span", properties: { className: ["w"] }, children: [{ type: "text", value: part }] },
      );
    }
    wrap(child);
    return [child];
  });
}

export function rehypeWords() {
  return (tree: Node) => wrap(tree);
}

const HEADLINE_MAX = 160;

export function splitHeadline(markdown: string): { headline: string | null; rest: string } {
  const text = markdown.replace(/^\s+/, "");
  const blockEnd = text.search(/\n\s*\n/);
  const first = blockEnd < 0 ? text : text.slice(0, blockEnd);
  if (!first || /^(#{1,6}\s|[-*+]\s|\d+[.)]\s|>|```|~~~|\||\s{4}|<)/.test(first)) return { headline: null, rest: markdown };
  const end = first.match(/^[\s\S]*?[.!?](?=\s|$)/);
  const headline = end ? end[0] : first;
  if (headline.length > HEADLINE_MAX) return { headline: null, rest: markdown };
  return { headline, rest: text.slice(headline.length).replace(/^[^\S\n]+/, "") };
}
