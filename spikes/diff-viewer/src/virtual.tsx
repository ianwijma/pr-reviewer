import { useRef } from "react";
import { CodeView } from "@pierre/diffs/react";
import type { CodeViewHandle, CodeViewItem, DiffLineAnnotation } from "@pierre/diffs/react";
import { parsePatchFiles as parse } from "@pierre/diffs";
import { genPatch } from "./genPatch";

type Finding = { kind: "ai-finding" | "thread"; text: string };

function buildItems(files: number, lines: number): CodeViewItem<Finding>[] {
  const parsed = parse(genPatch(files, lines));
  const items: CodeViewItem<Finding>[] = [];
  for (const p of parsed) {
    for (const fileDiff of p.files) {
      const annotations: DiffLineAnnotation<Finding>[] =
        items.length === 0
          ? [10, 4000]
              .filter((n) => n <= lines)
              .map((n) => ({
                side: "additions" as const,
                lineNumber: n,
                metadata: { kind: "ai-finding" as const, text: `AI finding at line ${n}` },
              }))
          : [];
      items.push({ id: fileDiff.name, type: "diff", fileDiff, annotations });
    }
  }
  return items;
}

export function VirtualView({ files, lines }: { files: number; lines: number }) {
  const handle = useRef<CodeViewHandle<Finding, undefined> | null>(null);
  const items = useRef<CodeViewItem<Finding>[] | null>(null);
  if (items.current === null) {
    const t0 = performance.now();
    items.current = buildItems(files, lines);
    (window as unknown as Record<string, unknown>).__parseMs = performance.now() - t0;
  }
  (window as unknown as Record<string, unknown>).__scrollToLine = (n: number) =>
    handle.current?.scrollTo({ type: "line", id: items.current![0].id, lineNumber: n, side: "additions", align: "start" });
  return (
    <CodeView<Finding>
      ref={handle as never}
      items={items.current}
      options={{ diffStyle: "unified" }}
      style={{ height: "80vh", overflow: "auto" }}
      renderAnnotation={(a: { metadata: Finding }, ..._rest: unknown[]) => (
        <div data-annotation data-kind={a.metadata.kind} style={{ padding: 8, background: "#eef" }}>
          {a.metadata.text}
        </div>
      )}
    />
  );
}
