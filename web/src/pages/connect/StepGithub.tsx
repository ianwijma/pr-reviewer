import { useTestGithubToken } from "../../api/hooks";
import type { TokenTestResult } from "../../generated/TokenTestResult";
import { SecretStoreNotice, useTokensInFile } from "../../shell/SecretStoreNotice";
import { ForgeBadge } from "./ForgeBadge";

const P = "connect";
const FINE_GRAINED_URL = "https://github.com/settings/personal-access-tokens/new";
const CLASSIC_URL = "https://github.com/settings/tokens/new?scopes=repo&description=prr";
const NEEDED = [
  "Pull requests: read and write",
  "Contents: read",
  "Checks: read",
  "Commit statuses: read",
  "Metadata: read",
];
const BB_NEEDED = ["read:pullrequest", "write:pullrequest", "read:repository", "read:workspace", "read:user"];

function kindLabel(kind: string): string {
  return kind === "fineGrained" || kind === "fine-grained" ? "fine-grained token" : `${kind} token`;
}

function Result({ result }: { result: TokenTestResult }) {
  const ok = result.missingScopes.length === 0;
  return (
    <div className="res" data-ui="tile" data-prr={`${P}.github.result`} data-state={ok ? "ok" : "missing"}>
      <div className="r" data-prr={`${P}.github.result.row`}>
        <span className="tick" data-ui="tick" data-prr={`${P}.github.result.tick`}>{ok ? "✓" : "!"}</span>
        <b data-prr={`${P}.github.result.login`}>{result.login}</b>
        <span data-text="secondary" data-prr={`${P}.github.result.host`}>github.com · {kindLabel(result.tokenKind)}</span>
      </div>
      <div className="r" data-prr={`${P}.github.result.scopes`}>
        <span data-text="secondary" data-prr={`${P}.github.result.scopes.label`}>Scopes found</span>
        {result.scopesFound.length === 0 ? (
          <span data-text="tertiary" data-prr={`${P}.github.result.scopes.none`}>none reported</span>
        ) : (
          result.scopesFound.map((s) => (
            <span key={s} className="chip low" data-ui="chip" data-tone="low" data-prr={`${P}.github.result.scopes.item`}>{s}</span>
          ))
        )}
      </div>
      {result.missingScopes.length > 0 && (
        <div className="r" data-prr={`${P}.github.result.missing`}>
          <span data-text="secondary" data-prr={`${P}.github.result.missing.label`}>Missing</span>
          {result.missingScopes.map((s) => (
            <span key={s} className="chip high" data-ui="chip" data-tone="high" data-prr={`${P}.github.result.missing.item`}>missing: {s}</span>
          ))}
        </div>
      )}
      {result.optionalScopes.length > 0 && (
        <div className="r" data-prr={`${P}.github.result.optional`}>
          <span data-text="secondary" data-prr={`${P}.github.result.optional.label`}>Optional</span>
          {result.optionalScopes.map((s) => (
            <span key={s} className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${P}.github.result.optional.item`}>{s} (optional, for merging)</span>
          ))}
        </div>
      )}
      {result.warnings.map((w) => (
        <div key={w} data-ui="notice" data-tone="warn" style={{ padding: "6px 8px", fontSize: 12 }} data-prr={`${P}.github.result.warning`}>{w}</div>
      ))}
    </div>
  );
}

export function StepGithub({
  token,
  onToken,
  login,
  saveError,
}: {
  token: string;
  onToken: (t: string) => void;
  login?: string;
  saveError?: string;
}) {
  const test = useTestGithubToken();
  const inFile = useTokensInFile();
  const canTest = token.trim() !== "" && !test.isPending;
  return (
    <div className="wi" data-prr={`${P}.content`}>
      <div data-prr={`${P}.welcome`}>
        <h1 data-prr={`${P}.welcome.title`}>Welcome to prr</h1>
        <div data-text="secondary" style={{ marginTop: 3, fontSize: 13 }} data-prr={`${P}.welcome.text`}>
          Review pull requests in bulk from GitHub and Bitbucket Cloud. Connect at least one forge to start. Tokens are kept in your OS keychain.
        </div>
      </div>

      <div className="two" data-prr={`${P}.forges`}>
        <div className="card" data-ui="card" data-prr={`${P}.github`}>
          <div className="ch" data-ui="card-header" data-prr={`${P}.github.header`}>
            <ForgeBadge forge="gh" prr={`${P}.github.header.forge`} />
            <h2 data-prr={`${P}.github.header.title`}>GitHub</h2>
            <span className="spacer" data-prr={`${P}.github.header.spacer`} />
            {login && (
              <span className="chip low" data-ui="chip" data-tone="low" data-prr={`${P}.github.header.status`}>Connected as {login}</span>
            )}
          </div>
          <div className="cb" data-prr={`${P}.github.body`}>
            <div className="field" data-prr={`${P}.github.token`}>
              <label data-ui="field-label" htmlFor="connect-github-token" data-prr={`${P}.github.token.label`}>Token (fine-grained or classic)</label>
              <div className="inp" data-ui="field" data-prr={`${P}.github.token.input`}>
                <input
                  id="connect-github-token"
                  type="password"
                  autoComplete="off"
                  spellCheck={false}
                  placeholder={login ? "Paste a new token to replace the stored one" : "github_pat_… or ghp_…"}
                  value={token}
                  onChange={(e) => {
                    onToken(e.target.value);
                    test.reset();
                  }}
                  data-prr={`${P}.github.token.input.value`}
                />
                <span className="spacer" data-prr={`${P}.github.token.input.spacer`} />
                <button
                  type="button"
                  className="btn sm"
                  data-ui="button"
                  data-size="sm"
                  disabled={!canTest}
                  onClick={() => test.mutate(token.trim())}
                  data-prr={`${P}.github.token.test`}
                >
                  {test.isPending ? "Testing…" : "Test"}
                </button>
              </div>
            </div>
            <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.github.help`}>
              <a href={FINE_GRAINED_URL} target="_blank" rel="noreferrer noopener" data-ui="link" data-prr={`${P}.github.help.link`}>Create a fine-grained token ↗</a>
              {" · "}
              <a href={CLASSIC_URL} target="_blank" rel="noreferrer noopener" data-ui="link" data-prr={`${P}.github.help.classic`}>or a classic token (scope repo) ↗</a>
            </div>
            <div className="glob" data-prr={`${P}.github.needed`}>
              {NEEDED.map((s) => (
                <span key={s} className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${P}.github.needed.scope`}>{s}</span>
              ))}
            </div>
            <div className="glob" data-prr={`${P}.github.extra`}>
              <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.github.extra.label`}>Optional extra</span>
              <span className="chip outline" data-ui="chip" data-tone="outline" data-optional data-prr={`${P}.github.extra.scope`}>Contents: write (optional, for merging)</span>
            </div>
            {test.data && <Result result={test.data} />}
            {test.error && (
              <div className="res" data-ui="notice" data-tone="bad" data-prr={`${P}.github.error`}>
                <b data-prr={`${P}.github.error.title`}>Test failed.</b>
                <span data-prr={`${P}.github.error.text`}>{test.error.message}</span>
              </div>
            )}
            {saveError && (
              <div className="res" data-ui="notice" data-tone="bad" data-prr={`${P}.github.save-error`}>
                <b data-prr={`${P}.github.save-error.title`}>Could not save the token.</b>
                <span data-prr={`${P}.github.save-error.text`}>{saveError}</span>
              </div>
            )}
          </div>
        </div>

        <div className="card" data-ui="card" data-disabled aria-disabled="true" data-prr={`${P}.bitbucket`}>
          <div className="ch" data-ui="card-header" data-prr={`${P}.bitbucket.header`}>
            <ForgeBadge forge="bb" prr={`${P}.bitbucket.header.forge`} />
            <h2 data-prr={`${P}.bitbucket.header.title`}>Bitbucket Cloud</h2>
            <span className="spacer" data-prr={`${P}.bitbucket.header.spacer`} />
            <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${P}.bitbucket.header.status`}>Comes in a later version</span>
          </div>
          <div className="cb" data-prr={`${P}.bitbucket.body`}>
            <div className="field" data-prr={`${P}.bitbucket.email`}>
              <label data-ui="field-label" htmlFor="connect-bb-email" data-prr={`${P}.bitbucket.email.label`}>Atlassian email</label>
              <div className="inp" data-ui="field" data-disabled data-prr={`${P}.bitbucket.email.input`}>
                <input id="connect-bb-email" type="email" disabled data-prr={`${P}.bitbucket.email.input.value`} />
              </div>
            </div>
            <div className="field" data-prr={`${P}.bitbucket.token`}>
              <label data-ui="field-label" htmlFor="connect-bb-token" data-prr={`${P}.bitbucket.token.label`}>API token</label>
              <div className="inp" data-ui="field" data-disabled data-prr={`${P}.bitbucket.token.input`}>
                <input id="connect-bb-token" type="password" disabled data-prr={`${P}.bitbucket.token.input.value`} />
                <span className="spacer" data-prr={`${P}.bitbucket.token.input.spacer`} />
                <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled data-disabled aria-disabled="true" data-prr={`${P}.bitbucket.token.test`}>Test</button>
              </div>
            </div>
            <div className="glob" data-prr={`${P}.bitbucket.needed`}>
              {BB_NEEDED.map((s) => (
                <span key={s} className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${P}.bitbucket.needed.scope`}>{s}</span>
              ))}
            </div>
          </div>
        </div>
      </div>

      <div className="card" data-ui="card" data-prr={`${P}.storage`}>
        <div className="ch" data-ui="card-header" data-prr={`${P}.storage.header`}>
          <h2 data-prr={`${P}.storage.header.title`}>Where tokens live</h2>
        </div>
        <div className="cb" data-prr={`${P}.storage.body`}>
          <SecretStoreNotice prr={`${P}.storage.warning`} />
          <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${P}.storage.body.text`}>
            {inFile ? "Tokens are kept in a protected file in the config folder." : "Tokens are kept in the OS keychain."} They never reach the browser, the AI process or the logs. Posting needs a click from you every time. You can add or remove accounts later in Settings.
          </div>
        </div>
      </div>
    </div>
  );
}
