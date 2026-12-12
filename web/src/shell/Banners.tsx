import { Link } from "@tanstack/react-router";
import { useLive, type BannerState } from "../api/events";
import { useEngines, useRefreshEngines } from "../api/ai";
import { useSettings, useSync } from "../api/hooks";
import { clockTime, relativeIn, useNow } from "./time";
import { UpdateNotice } from "./UpdateNotice";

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

/** What the AI banners need beyond the event: when the limit pause ends, and whether hand-over is on. */
interface AiInfo {
  pausedUntil: string | null | undefined;
  handOver: boolean;
}

function view(b: BannerState, resetAt: string | undefined, now: number, ai: AiInfo): View {
  const f = FORGE_COPY[b.forge];
  switch (b.kind) {
    case "aiEngineMissing":
      return {
        tone: "warn",
        role: "status",
        title: b.message,
        body: "AI reviews and chat cannot start with this engine. Fix it, then check again.",
      };
    case "aiLimit": {
      const at = ai.pausedUntil ? Date.parse(ai.pausedUntil) : NaN;
      // The server's text names the engine and the time; with a parsed reset time the clock and the countdown show.
      const title = Number.isNaN(at) ? b.message : `${b.message.replace(/, paused.*$/, "")}. Queue paused until ${clockTime(at)} (${relativeIn(at, now)}).`;
      const note = ai.handOver
        ? "Hand-over is on: new reviews move to the other engine when it is ready. Chats stop."
        : "Queued jobs wait until then. Running chats stopped. Hand-over to the other engine is off.";
      return { tone: "warn", role: "status", title, body: note };
    }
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
    case "forgeDown":
      return { tone: "muted", role: "status", title: `${f.name} is down: ${f.host} answered with a server error`, body: `${b.message} prr tries again on its own. Posting is off until it is back.` };
    case "syncFailed": {
      // The server's text starts with the title ("Sync with GitHub failed: http 422..."): show the title once, the detail below.
      const title = `Sync with ${f.name} failed`;
      const detail = b.message.startsWith(title) ? b.message.slice(title.length).replace(/^[\s:.,-]+/, "") : b.message;
      return { tone: "bad", role: "alert", title, body: detail };
    }
    case "ssoRequired":
      return { tone: "warn", role: "status", title: "SAML SSO authorisation needed", body: b.message };
  }
}

/** Banner area from SSE state; one banner at a time (the server sends the latest). */
export function Banners() {
  const { banner, budgets } = useLive();
  const sync = useSync();
  const now = useNow(30_000);
  const isAi = banner?.kind === "aiLimit" || banner?.kind === "aiEngineMissing";
  const engines = useEngines(isAi);
  const settings = useSettings();
  const recheck = useRefreshEngines();
  if (!banner) {
    return (
      <div data-prr="app.banners">
        <UpdateNotice />
      </div>
    );
  }
  const limited = (engines.data?.engines ?? []).find((e) => e.pauseReason === "limit" && e.pausedUntil);
  const v = view(banner, budgets[banner.forge]?.resetAt, now, {
    pausedUntil: limited?.pausedUntil,
    handOver: settings.data?.ai?.handOver ?? false,
  });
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
          {(banner.kind === "offline" || banner.kind === "forgeDown" || banner.kind === "syncFailed") && (
            <button type="button" className={btn} data-ui="button" data-variant="primary" data-size="sm" disabled={sync.isPending} onClick={() => sync.mutate()} data-prr="app.banners.item.actions.main">
              Retry now
            </button>
          )}
          {banner.kind === "aiEngineMissing" && (
            <>
              <Link to="/settings/$tab" params={{ tab: "ai" }} className="btn sm" data-ui="button" data-size="sm" data-prr="app.banners.item.actions.settings">
                AI engines
              </Link>
              <button type="button" className={btn} data-ui="button" data-variant="primary" data-size="sm" disabled={recheck.isPending} onClick={() => recheck.mutate()} data-prr="app.banners.item.actions.main">
                Re-check
              </button>
            </>
          )}
          {banner.kind === "aiLimit" && (
            <Link to="/jobs" className={btn} data-ui="button" data-variant="primary" data-size="sm" data-prr="app.banners.item.actions.main">
              Open AI jobs
            </Link>
          )}
          {banner.kind === "ssoRequired" && banner.url && (
            <a href={banner.url} target="_blank" rel="noreferrer" className={btn} data-ui="button" data-variant="primary" data-size="sm" data-prr="app.banners.item.actions.main">
              Authorise token
            </a>
          )}
        </div>
      </div>
      <UpdateNotice />
    </div>
  );
}
