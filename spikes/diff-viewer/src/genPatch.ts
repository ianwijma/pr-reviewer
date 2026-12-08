// Builds a git unified patch string in memory (nothing is written to disk).
// Every 10th line is a changed line (one deletion + one addition); the rest is context.
export function genFilePatch(path: string, lines: number): string {
  const out: string[] = [
    `diff --git a/${path} b/${path}`,
    "index 1111111..2222222 100644",
    `--- a/${path}`,
    `+++ b/${path}`,
    `@@ -1,${lines} +1,${lines} @@`,
  ];
  for (let i = 1; i <= lines; i++) {
    if (i % 10 === 0) {
      out.push(`-  const value${i} = compute(${i}, "old");`);
      out.push(`+  const value${i} = compute(${i}, "new"); // changed ${i}`);
    } else {
      out.push(`   const value${i} = compute(${i}, "same");`);
    }
  }
  return out.join("\n") + "\n";
}

export function genPatch(files: number, linesPerFile: number): string {
  const parts: string[] = [];
  for (let f = 0; f < files; f++) {
    parts.push(genFilePatch(`src/module${f}.ts`, linesPerFile));
  }
  return parts.join("");
}
