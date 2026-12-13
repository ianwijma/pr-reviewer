import { useId, type ReactNode } from "react";
import { useTestBitbucket } from "../api/hooks";

/** Where Atlassian API tokens are made (plan 4.4: Basic auth, email + API token). */
export const BITBUCKET_TOKEN_URL = "https://id.atlassian.com/manage-profile/security/api-tokens";

/** The 5 scopes of the token (spec 5.3). Write is only proven on the first write. */
export const BITBUCKET_SCOPES = [
  "read:user:bitbucket",
  "read:workspace:bitbucket",
  "read:repository:bitbucket",
  "read:pullrequest:bitbucket",
  "write:pullrequest:bitbucket",
] as const;

/**
 * Email + API token fields, the token page link, the 5 scopes and a Test button, shared by the
 * Connect card and Settings > Accounts. `prr` is the hook prefix of the surrounding card.
 * `children` are extra buttons placed next to Test.
 */
export function BitbucketForm({
  prr,
  email,
  token,
  onEmail,
  onToken,
  tokenPlaceholder = "Atlassian API token",
  children,
}: {
  prr: string;
  email: string;
  token: string;
  onEmail: (v: string) => void;
  onToken: (v: string) => void;
  tokenPlaceholder?: string;
  children?: ReactNode;
}) {
  const test = useTestBitbucket();
  const id = useId();
  const ready = email.trim() !== "" && token.trim() !== "";
  const edit = (fn: (v: string) => void) => (v: string) => {
    fn(v);
    test.reset();
  };
  return (
    <>
      <div className="field" data-prr={`${prr}.email`}>
        <label data-ui="field-label" htmlFor={`${id}-email`} data-prr={`${prr}.email.label`}>Atlassian email</label>
        <div className="inp" data-ui="field" data-prr={`${prr}.email.input`}>
          <input
            id={`${id}-email`}
            type="email"
            autoComplete="off"
            spellCheck={false}
            placeholder="you@example.com"
            value={email}
            onChange={(e) => edit(onEmail)(e.target.value)}
            data-prr={`${prr}.email.input.value`}
          />
        </div>
      </div>
      <div className="field" data-prr={`${prr}.token`}>
        <label data-ui="field-label" htmlFor={`${id}-token`} data-prr={`${prr}.token.label`}>API token</label>
        <div className="inp" data-ui="field" data-prr={`${prr}.token.input`}>
          <input
            id={`${id}-token`}
            type="password"
            autoComplete="off"
            spellCheck={false}
            placeholder={tokenPlaceholder}
            value={token}
            onChange={(e) => edit(onToken)(e.target.value)}
            data-prr={`${prr}.token.input.value`}
          />
          <span className="spacer" data-prr={`${prr}.token.input.spacer`} />
          <button
            type="button"
            className="btn sm"
            data-ui="button"
            data-size="sm"
            disabled={!ready || test.isPending}
            onClick={() => test.mutate({ email: email.trim(), token: token.trim() })}
            data-prr={`${prr}.token.test`}
          >
            {test.isPending ? "Testing…" : "Test"}
          </button>
          {children}
        </div>
      </div>
      <ol data-text="secondary" style={{ fontSize: 12, margin: 0, paddingLeft: 18, listStyle: "decimal" }} data-prr={`${prr}.help`}>
        <li data-prr={`${prr}.help.open`}>
          <a href={BITBUCKET_TOKEN_URL} target="_blank" rel="noreferrer noopener" data-ui="link" data-prr={`${prr}.help.link`}>
            Open Atlassian API tokens ↗
          </a>
        </li>
        <li data-prr={`${prr}.help.create`}>Create API token with scopes, app Bitbucket</li>
        <li data-prr={`${prr}.help.scopes`}>Tick these scopes:</li>
      </ol>
      <div className="glob" data-prr={`${prr}.needed`}>
        {BITBUCKET_SCOPES.map((s) => (
          <span key={s} className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${prr}.needed.scope`}>{s}</span>
        ))}
      </div>
      <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${prr}.paste`}>4. Paste the token above.</div>
      <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${prr}.write-note`}>
        Write access cannot be tested without writing. It is checked on your first write.
      </div>
      {test.data && (
        <div className="res" data-ui="tile" data-state="ok" data-prr={`${prr}.result`}>
          <div className="r" data-prr={`${prr}.result.row`}>
            <span className="tick" data-ui="tick" data-prr={`${prr}.result.tick`}>✓</span>
            <b data-prr={`${prr}.result.login`}>{test.data.displayName ?? test.data.login}</b>
            <span data-text="secondary" data-prr={`${prr}.result.nickname`}>{test.data.login}</span>
            <span data-text="secondary" data-prr={`${prr}.result.host`}>bitbucket.org</span>
          </div>
          <div className="r" data-prr={`${prr}.result.workspaces`}>
            <span data-text="secondary" data-prr={`${prr}.result.workspaces.label`}>
              {test.data.workspaces.length === 1 ? "Workspace found" : "Workspaces found"}
            </span>
            {test.data.workspaces.length === 0 ? (
              <span data-text="tertiary" data-prr={`${prr}.result.workspaces.none`}>none</span>
            ) : (
              test.data.workspaces.map((w) => (
                <span key={w} className="chip low" data-ui="chip" data-tone="low" data-prr={`${prr}.result.workspaces.item`}>{w}</span>
              ))
            )}
          </div>
        </div>
      )}
      {test.error && (
        <div className="res" data-ui="notice" data-tone="bad" data-prr={`${prr}.error`}>
          <b data-prr={`${prr}.error.title`}>Test failed.</b>{" "}
          <span data-prr={`${prr}.error.text`}>{test.error.message}</span>
        </div>
      )}
    </>
  );
}
