/** Author chips (decisions 203, 207, 208): one pure function says which chips an author gets. */

export type AuthorChipKind = "bot" | "ai" | "external";

/** Logins of well-known AI coding agents (lower case, without a `[bot]` suffix). Detection by login only: no forge call. */
const AI_AUTHORS = new Set([
  "copilot",
  "copilot-swe-agent",
  "devin-ai-integration",
  "claude",
  "codex",
  "chatgpt-codex-connector",
  "cursoragent",
  "cursor",
  "google-labs-jules",
  "sweep-ai",
  "codegen-sh",
  "openhands-agent",
]);

/**
 * True when the author is a known AI agent. A guess from the login, so the UI says "(detected)".
 * Only a bot account counts (`isBot` or a `[bot]` suffix): a person called "Claude" is not an AI.
 */
export function isAiAuthor(author: { login: string; isBot: boolean }): boolean {
  const login = author.login.trim().toLowerCase();
  if (!author.isBot && !login.endsWith("[bot]")) return false;
  return AI_AUTHORS.has(login.replace(/\[bot\]$/, ""));
}

/**
 * Chips of a PR author, in display order. A bot gets the Bot chip and never the External contributor chip;
 * a known AI agent also gets the AI chip.
 */
export function authorChips(pr: { author: { login: string; isBot: boolean }; externalContributor: boolean }): AuthorChipKind[] {
  const out: AuthorChipKind[] = [];
  if (pr.author.isBot) out.push("bot");
  if (isAiAuthor(pr.author)) out.push("ai");
  if (pr.externalContributor && !pr.author.isBot) out.push("external");
  return out;
}
