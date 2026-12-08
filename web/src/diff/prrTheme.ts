/**
 * The `prr` Shiki theme (spec 6.3): every token colour is a CSS variable from the prr theme tokens
 * (`--syn-kw`, `--syn-str`, `--syn-fn`, `--syn-cm`, default `--text`). Shiki writes them into inline
 * `style="color:var(--syn-kw)"`, so switching theme or light / dark mode recolours the code without
 * highlighting again. The variables inherit into the shadow root of the diff.
 */
export const SYN = {
  keyword: "var(--syn-kw)",
  string: "var(--syn-str)",
  function: "var(--syn-fn)",
  comment: "var(--syn-cm)",
  text: "var(--text)",
} as const;

const rule = (scope: string[], foreground: string) => ({ scope, settings: { foreground } });

export const prrShikiTheme = {
  name: "prr",
  type: "light" as const,
  fg: SYN.text,
  bg: "var(--surface)",
  colors: {} as Record<string, string>,
  settings: [
    { settings: { foreground: SYN.text, background: "var(--surface)" } },
    rule(["comment", "punctuation.definition.comment", "string.comment"], SYN.comment),
    rule(
      [
        "keyword",
        "keyword.control",
        "keyword.operator.new",
        "keyword.operator.expression",
        "storage",
        "storage.type",
        "storage.modifier",
        "constant.language",
        "variable.language",
      ],
      SYN.keyword,
    ),
    rule(["string", "string.quoted", "string.template", "string.regexp", "constant.character.escape"], SYN.string),
    rule(
      [
        "entity.name.function",
        "support.function",
        "meta.function-call entity.name.function",
        "entity.name.type",
        "entity.name.class",
        "support.type",
        "support.class",
        "constant.numeric",
      ],
      SYN.function,
    ),
  ],
};
