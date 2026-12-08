import { createElement, useMemo, type ReactNode } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";

const TAGS = [
  "h1", "h2", "h3", "h4", "h5", "h6", "p", "ul", "ol", "li", "blockquote", "pre", "hr", "br",
  "em", "strong", "del", "table", "thead", "tbody", "tr", "th", "td",
] as const;

const HOOK_NAME: Record<string, string> = {
  h1: "heading", h2: "heading", h3: "heading", h4: "heading", h5: "heading", h6: "heading",
  p: "paragraph", ul: "list", ol: "list", li: "item", blockquote: "quote", pre: "pre", hr: "rule", br: "break",
  em: "emphasis", strong: "strong", del: "strike", table: "table", thead: "table.head", tbody: "table.body",
  tr: "table.row", th: "table.cell", td: "table.cell",
};

const HEADINGS = new Set(["h1", "h2", "h3", "h4", "h5", "h6"]);

function components(prr: string): Components {
  const out: Record<string, unknown> = {};
  for (const tag of TAGS) {
    const name = `${prr}.${HOOK_NAME[tag]}`;
    // The mockup shows every heading level as a small h3.
    const as = HEADINGS.has(tag) ? "h3" : tag;
    out[tag] = ({ node: _node, children, ...props }: { node?: unknown; children?: ReactNode } & Record<string, unknown>) =>
      createElement(as, { ...props, "data-prr": name }, children);
  }
  out.code = ({ node: _node, children, className }: { node?: unknown; children?: ReactNode; className?: string }) =>
    createElement("code", { className, "data-prr": `${prr}.code` }, children);
  out.a = ({ node: _node, children, href }: { node?: unknown; children?: ReactNode; href?: string }) =>
    createElement("a", { href, target: "_blank", rel: "noopener noreferrer", "data-ui": "link", "data-prr": `${prr}.link` }, children);
  // Remote images are not loaded (no tracking pixels): show a link with the alt text instead.
  out.img = ({ node: _node, src, alt }: { node?: unknown; src?: string; alt?: string }) =>
    createElement("a", { href: src, target: "_blank", rel: "noopener noreferrer", "data-ui": "link", "data-prr": `${prr}.image` }, alt || "image");
  out.input = ({ node: _node, checked }: { node?: unknown; checked?: boolean }) =>
    createElement("input", { type: "checkbox", checked: !!checked, disabled: true, readOnly: true, "data-prr": `${prr}.task` });
  return out as Components;
}

/**
 * Sanitized markdown (B4, B12): react-markdown without any HTML plugin, so raw HTML in a body is never
 * rendered, links get a safe protocol list (library default) and open in a new tab, images become links.
 * Every element carries a `data-prr` hook under `prr`.
 */
export function Markdown({ text, prr }: { text: string; prr: string }) {
  const comps = useMemo(() => components(prr), [prr]);
  return (
    <ReactMarkdown remarkPlugins={[remarkGfm]} components={comps} skipHtml>
      {text}
    </ReactMarkdown>
  );
}
