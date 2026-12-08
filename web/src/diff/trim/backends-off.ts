// Stub for the non-default highlighter backends ("highlights" and "shiki-wasm").
// @pierre/diffs only reaches them when options.preferredHighlighter is set to
// one of them; the default is "shiki-js", so these are dead code for us.
const off = (): never => {
  throw new Error("This highlighter backend is trimmed from the bundle; use the default shiki-js.");
};
export const LiveTokenizer = class {
  constructor() {
    off();
  }
};
export const codeToTokens = off;
export const isSupportedLanguage = off;
export const registerLanguages = off;
export const createOnigurumaEngine = off;
export default off;
