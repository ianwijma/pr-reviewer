import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { PatchDiff } from "@pierre/diffs/react";
import type { DiffLineAnnotation } from "@pierre/diffs/react";
import { VirtualView } from "./virtual";

// Single-file unified patch (git format). PatchDiff accepts exactly one file;
// multi-file patches go through parsePatchFiles + CodeView (see virtual.tsx).
const PATCH = `diff --git a/src/greet.ts b/src/greet.ts
index 1111111..2222222 100644
--- a/src/greet.ts
+++ b/src/greet.ts
@@ -1,3 +1,4 @@
 export function greet(name: string): string {
-  return "Hello " + name;
+  const clean = name.trim();
+  return \`Hello \${clean}\`;
 }
`;

// Metadata we attach to a line: an AI finding or a comment thread.
type Finding = { kind: "ai-finding" | "thread"; text: string };

const annotations: DiffLineAnnotation<Finding>[] = [
  {
    side: "additions",
    lineNumber: 3,
    metadata: { kind: "ai-finding", text: "AI: name.trim() does not handle null." },
  },
];

function App() {
  return (
    <PatchDiff<Finding>
      patch={PATCH}
      options={{ diffStyle: "unified" }}
      lineAnnotations={annotations}
      renderAnnotation={(a) => (
        <div data-annotation data-kind={a.metadata.kind} style={{ padding: 8, background: "#eef" }}>
          {a.metadata.text}
        </div>
      )}
    />
  );
}

// Views by hash: (none) small, #virtual 5,000-line single file, #files 200 files x 25 lines.
const view = location.hash.slice(1);
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {view === "virtual" ? (
      <VirtualView files={1} lines={5000} />
    ) : view === "files" ? (
      <VirtualView files={200} lines={25} />
    ) : (
      <App />
    )}
  </StrictMode>,
);
