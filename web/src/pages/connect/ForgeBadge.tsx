import { ForgeLogo } from "../inbox/ForgeLogo";

/** Connect pages use the mockup's short names ("gh" / "bb"); the logo itself is shared with the inbox. */
export function ForgeBadge({ forge, prr }: { forge: "gh" | "bb"; prr: string }) {
  return <ForgeLogo forge={forge === "gh" ? "github" : "bitbucket"} prr={prr} />;
}
