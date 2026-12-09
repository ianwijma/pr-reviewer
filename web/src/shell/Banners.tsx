import { Link } from "@tanstack/react-router";
import { useLive, type BannerState } from "../api/events";
import { useSync } from "../api/hooks";
import { clockTime, relativeIn, useNow } from "./time";

type Tone = "bad" | "warn" | "muted";

interface View {
  tone: Tone;
  role: "alert" | "status";
  title: string;
  body: string;
}

const FORGE_COPY = {
  github: { name: "GitHub", host: "github.com", tokenTitle: "GitHub token is not valid" },
  bitbucket: { name: "Bitbucket", host: "bitbucket.org", tokenTitle: "Bitbucket token stopped working" },
} as const;

function view(b: BannerState, resetAt: string | undefined, now: number): View {
  const f = FORGE_COPY[b.forge];
  switch (b.kind) {
    case "tokenInvalid":
      return { tone: "bad", role: "alert", title: f.tokenTitle, body: b.message };
    case "rateLimited": {
      const at = resetAt ? Date.parse(resetAt) : NaN;
      const title = Number.isNaN(at)
        ? `${f.name} rate limit used up`
        : `${f.name} rate limit used up. Resets at ${clockTime(at)} (${relativeIn(at, now)}).`;
      return { tone: "warn", role: "status", title, body: b.message };
    }
    case "offline":
      return { tone: "muted", role: "status", title: `Offline: ${f.host} is not answering`, body: b.message };
    case "ssoRequired":
      return { tone: "warn", role: "status", title: "SAML SSO authorisation needed", body: b.message };
  }
}

/** Banner area from SSE state; one banner at a time (the server sends the latest). */
export function Banners() {
  const { banner, budgets } = useLive();
  const sync = useSync();
  const now = useNow(30_000);
  if (!banner) return <div data-prr="app.banners" />;
  const v = view(banner, budgets[banner.forge]?.resetAt, now);
  const btn = "btn sm primary";
  return (
    <div data-prr="app.banners">
      <div className={`banner ${v.tone}`} data-ui="banner" data-tone={v.tone} data-kind={banner.kind} role={v.role} data-prr="app.banners.item">
        <div className="t flex-1 min-w-0" data-prr="app.banners.item.text">
          <b className="block" data-prr="app.banners.item.title">{v.title}</b>
          <span data-prr="app.banners.item.body">{v.body}</span>
        </div>
        <div className="acts flex items-center gap-2 flex-none" data-prr="app.banners.item.actions">
          {banner.kind === "tokenInvalid" && (
            <Link to="/settings/$tab" params={{ tab: "accounts" }} className={btn} data-ui="button" data-variant="primary" data-size="sm" data-prr="app.banners.item.actions.main">
              Fix in Settings
            </Link>
          )}
          {banner.kind === "offline" && (
            <button type="button" className={btn} data-ui="button" data-variant="primary" data-size="sm" onClick={() => sync.mutate()} data-prr="app.banners.item.actions.main">
              Retry now
            </button>
          )}
          {banner.kind === "ssoRequired" && banner.url && (
            <a href={banner.url} target="_blank" rel="noreferrer" className={btn} data-ui="button" data-variant="primary" data-size="sm" data-prr="app.banners.item.actions.main">
              Authorise token
            </a>
          )}
        </div>
      </div>
    </div>
  );
}
