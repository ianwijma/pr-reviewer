import { useState } from "react";
import { useAddGithubAccount, useAppState, useRemoveAccount, useTestGithubToken } from "../../api/hooks";
import type { AccountView } from "../../generated/AccountView";
import type { TokenTestResult } from "../../generated/TokenTestResult";
import { SecretStoreNotice } from "../../shell/SecretStoreNotice";

const KIND_LABEL = { classic: "Classic token", fineGrained: "Fine-grained token" } as const;

function Account({ account, store }: { account: AccountView; store: string }) {
  const p = "settings.accounts.connected.account";
  const [token, setToken] = useState("");
  const [result, setResult] = useState<TokenTestResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const test = useTestGithubToken();
  const replace = useAddGithubAccount();
  const remove = useRemoveAccount();

  const runTest = () =>
    test.mutate(token, {
      onSuccess: (r) => {
        setResult(r);
        setError(null);
      },
      onError: (e) => setError(e.message),
    });
  const runReplace = () =>
    replace.mutate(token, {
      onSuccess: () => {
        setToken("");
        setResult(null);
        setError(null);
      },
      onError: (e) => setError(e.message),
    });

  return (
    <div className="acct" data-ui="tile" data-prr={p}>
      <div className="r1" data-prr={`${p}.row`}>
        <span className="forge gh" data-ui="forge" data-forge="gh" data-prr={`${p}.forge`}>GH</span>
        <b data-prr={`${p}.name`}>{account.login}</b>
        <span data-text="secondary" data-prr={`${p}.host`}>{account.host}</span>
        <span className="spacer" style={{ flex: 1 }} data-prr={`${p}.spacer`} />
        <span className="chip low" data-ui="chip" data-tone="low" data-prr={`${p}.status`}>Connected</span>
      </div>
      {result && (
        <div className="r2" data-prr={`${p}.scopes`}>
          <span className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${p}.scope`}>{KIND_LABEL[result.tokenKind]} for {result.login}</span>
          {result.scopesFound.map((s) => (
            <span key={s} className="chip outline" data-ui="chip" data-tone="outline" data-prr={`${p}.scope`}>{s}</span>
          ))}
          {result.missingScopes.map((s) => (
            <span key={s} className="chip high" data-ui="chip" data-tone="high" data-prr={`${p}.scope`}>missing: {s}</span>
          ))}
          {result.optionalScopes.map((s) => (
            <span key={s} className="chip" data-ui="chip" data-prr={`${p}.scope`}>{s} (optional, for merging)</span>
          ))}
        </div>
      )}
      {result?.warnings.map((w) => (
        <div key={w} data-text="secondary" data-tone="warn" style={{ fontSize: 12 }} data-prr={`${p}.note`}>{w}</div>
      ))}
      <div data-text="secondary" style={{ fontSize: 12 }} data-prr={`${p}.note`}>
        {KIND_LABEL[account.tokenKind]} · stored in {store === "keychain" ? "the OS keychain" : "a file in the config folder"}
      </div>
      <div className="field" data-prr={`${p}.token`}>
        <label htmlFor={`token-${account.id}`} data-ui="field-label" data-prr={`${p}.token.label`}>New token for {account.login}</label>
        <div className="inp" data-ui="field" data-prr={`${p}.token.input`}>
          <input
            id={`token-${account.id}`}
            type="password"
            autoComplete="off"
            value={token}
            onChange={(e) => setToken(e.target.value)}
            placeholder="Paste GitHub token"
            style={{ flex: 1, minWidth: 0, background: "transparent", border: 0, outline: 0, color: "inherit", font: "inherit" }}
            data-prr={`${p}.token.input.field`}
          />
          <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={!token || test.isPending} onClick={runTest} data-prr={`${p}.token.test`}>Test</button>
          <button type="button" className="btn sm soft" data-ui="button" data-variant="soft" data-size="sm" disabled={!token || replace.isPending} onClick={runReplace} data-prr={`${p}.token.replace`}>Replace token</button>
        </div>
      </div>
      {error && <div role="alert" data-text="secondary" data-tone="bad" style={{ fontSize: 12 }} data-prr={`${p}.error`}>{error}</div>}
      <div className="acct-actions" data-prr={`${p}.actions`}>
        <span className="spacer" data-prr={`${p}.actions.spacer`} />
        {confirmRemove ? (
          <>
            <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${p}.actions.ask`}>Remove {account.login} and its token?</span>
            <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setConfirmRemove(false)} data-prr={`${p}.actions.cancel`}>Cancel</button>
            <button type="button" className="btn sm primary" data-ui="button" data-variant="primary" data-size="sm" disabled={remove.isPending} onClick={() => remove.mutate(account.id)} data-prr={`${p}.actions.confirm`}>Remove</button>
          </>
        ) : (
          <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setConfirmRemove(true)} data-prr={`${p}.actions.remove`}>Remove</button>
        )}
      </div>
    </div>
  );
}

export function AccountsTab() {
  const state = useAppState();
  const accounts = (state.data?.accounts ?? []).filter((a) => a.forge === "github");
  const store = state.data?.secretStore ?? "keychain";
  return (
    <>
      <div className="card" data-ui="card" data-prr="settings.accounts.connected">
        <div className="ch" data-ui="card-header" data-prr="settings.accounts.connected.header">
          <h2 data-prr="settings.accounts.connected.header.title">Connected accounts</h2>
          <span className="chip" data-ui="chip" data-prr="settings.accounts.connected.header.count">{accounts.length}</span>
        </div>
        <div className="cb" data-prr="settings.accounts.connected.body">
          {accounts.map((a) => (
            <Account key={a.id} account={a} store={store} />
          ))}
          {accounts.length === 0 && (
            <span data-text="secondary" data-prr="settings.accounts.connected.empty">No account connected. Go to Connect to add one.</span>
          )}
          <div className="acct" data-ui="tile" data-disabled="" data-prr="settings.accounts.connected.account">
            <div className="r1" data-prr="settings.accounts.connected.account.row">
              <span className="forge bb" data-ui="forge" data-forge="bb" data-prr="settings.accounts.connected.account.forge">BB</span>
              <b data-prr="settings.accounts.connected.account.name">Bitbucket Cloud</b>
              <span className="spacer" style={{ flex: 1 }} data-prr="settings.accounts.connected.account.spacer" />
              <span className="chip" data-ui="chip" data-prr="settings.accounts.connected.account.status">Comes in a later version</span>
            </div>
          </div>
        </div>
      </div>

      <div className="col" data-prr="settings.accounts.column">
        <div className="card" data-ui="card" data-prr="settings.accounts.add">
          <div className="ch" data-ui="card-header" data-prr="settings.accounts.add.header">
            <h2 data-prr="settings.accounts.add.header.title">Add another account</h2>
          </div>
          <div className="cb" data-prr="settings.accounts.add.body">
            <div data-text="secondary" style={{ fontSize: 12 }} data-prr="settings.accounts.add.help">One GitHub account in this version. More accounts come later.</div>
            <div style={{ display: "flex", gap: 6, justifyContent: "flex-end" }} data-prr="settings.accounts.add.actions">
              <button type="button" className="btn sm primary" data-ui="button" data-variant="primary" data-size="sm" data-disabled="" disabled data-prr="settings.accounts.add.actions.add">Add account</button>
            </div>
          </div>
        </div>
        <div className="card" data-ui="card" data-prr="settings.accounts.storage">
          <div className="ch" data-ui="card-header" data-prr="settings.accounts.storage.header">
            <h2 data-prr="settings.accounts.storage.header.title">Where tokens live</h2>
          </div>
          <div className="cb" data-prr="settings.accounts.storage.body">
            <SecretStoreNotice prr="settings.accounts.storage.warning" />
            <div data-text="secondary" style={{ fontSize: 12.5 }} data-prr="settings.accounts.storage.body.text">
              {store === "keychain"
                ? "Tokens are kept in the OS keychain. They never reach the browser, the AI process or the logs."
                : "Tokens are kept in a protected file in the config folder because no OS keychain is available. They never reach the browser, the AI process or the logs."}
            </div>
          </div>
        </div>
      </div>
    </>
  );
}
