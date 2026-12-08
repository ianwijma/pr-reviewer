/** Languages the trimmed Shiki catalog knows (src/diff/trim/langs.ts). Everything else is plain text. */
const BY_EXT: Record<string, string> = {
  ts: "typescript", mts: "typescript", cts: "typescript", tsx: "tsx",
  js: "javascript", mjs: "javascript", cjs: "javascript", jsx: "jsx",
  json: "json", jsonc: "jsonc", css: "css", scss: "scss", html: "html", htm: "html",
  md: "markdown", markdown: "markdown", yml: "yaml", yaml: "yaml", toml: "toml",
  rs: "rust", go: "go", py: "python", java: "java", c: "c", h: "c",
  cc: "cpp", cpp: "cpp", cxx: "cpp", hpp: "cpp", cs: "csharp",
  sh: "shellscript", bash: "shellscript", zsh: "shellscript", sql: "sql", diff: "diff", patch: "diff",
  rb: "ruby", php: "php", kt: "kotlin", kts: "kotlin", swift: "swift", xml: "xml", svg: "xml",
};

const BY_NAME: Record<string, string> = { dockerfile: "dockerfile" };

/** Language id for a path, or `text` when it is not in the trimmed catalog (never throws). */
export function langFor(path: string): string {
  const base = (path.split("/").pop() ?? path).toLowerCase();
  const named = BY_NAME[base];
  if (named) return named;
  const dot = base.lastIndexOf(".");
  if (dot < 0) return "text";
  return BY_EXT[base.slice(dot + 1)] ?? "text";
}
