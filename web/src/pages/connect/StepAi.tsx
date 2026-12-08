import { ForgeBadge } from "./ForgeBadge";

const P = "connect-ai";

export function StepAi({ login, repoCount, error }: { login?: string; repoCount: number; error?: string }) {
  return (
    <div className="wi" data-prr={`${P}.content`}>
      <div data-prr={`${P}.intro`}>
        <h1 data-prr={`${P}.intro.title`}>Check your AI engines</h1>
        <div data-text="secondary" style={{ marginTop: 3, fontSize: 13 }} data-prr={`${P}.intro.text`}>
          prr runs the Claude Code and Codex command line tools you already have, on your own login. The AI never posts, approves or merges, and it never starts by itself.
        </div>
      </div>

      <div className="two ai" data-prr={`${P}.layout`}>
        <div className="card" data-ui="card" data-prr={`${P}.engines`}>
          <div className="ch" data-ui="card-header" data-prr={`${P}.engines.header`}>
            <h2 data-prr={`${P}.engines.header.title`}>Engines found on this machine</h2>
          </div>
          <div className="cb" data-prr={`${P}.engines.body`}>
            <div className="empty-box" data-ui="empty" data-prr={`${P}.engines.empty`}>
              <b data-prr={`${P}.engines.empty.title`}>Comes in a later version</b>
            </div>
          </div>
        </div>

        <div className="card" data-ui="card" data-prr={`${P}.summary`}>
          <div className="ch" data-ui="card-header" data-prr={`${P}.summary.header`}>
            <h2 data-prr={`${P}.summary.header.title`}>Ready to start</h2>
          </div>
          <div className="cb" data-prr={`${P}.summary.body`}>
            <div className="sum" data-prr={`${P}.summary.list`}>
              <div className="row" data-prr={`${P}.summary.row`}>
                <ForgeBadge forge="gh" prr={`${P}.summary.row.forge`} />
                <span data-prr={`${P}.summary.row.text`}>{login ? `${login} · connected` : "No GitHub account connected yet"}</span>
              </div>
              <div className="row" data-prr={`${P}.summary.row`}>
                <span data-prr={`${P}.summary.row.text`}>{repoCount} {repoCount === 1 ? "repo" : "repos"} watched</span>
              </div>
            </div>
            <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.summary.note`}>
              Finish opens the inbox and starts the first sync. You can change everything later in Settings.
            </div>
            {error && (
              <div data-ui="notice" data-tone="bad" style={{ padding: "6px 8px", fontSize: 12 }} data-prr={`${P}.summary.error`}>
                <b data-prr={`${P}.summary.error.title`}>Could not finish.</b> {error}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
