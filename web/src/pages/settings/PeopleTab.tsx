import { useMemo, useState } from "react";
import { useAppState, useWatchedRepos } from "../../api/hooks";
import {
  useAddPerson,
  useBitbucketMembers,
  useCreateGroup,
  useDeleteGroup,
  usePatchGroup,
  useRemovePerson,
  useWatchedGroups,
} from "../../api/people";
import { Switch } from "../../components/AiEngineParts";
import type { AccountView } from "../../generated/AccountView";
import type { WatchedGroup } from "../../generated/WatchedGroup";
import { ForgeLogo, forgeName } from "../inbox/ForgeLogo";

const P = "settings.people";

const errorText = (e: unknown, fallback: string) => (e instanceof Error && e.message ? e.message : fallback);

function Problem({ error, fallback, prr }: { error: unknown; fallback: string; prr: string }) {
  if (!error) return null;
  return (
    <span role="alert" data-ui="notice" data-tone="bad" style={{ padding: "4px 8px", fontSize: 12 }} data-prr={prr}>
      {errorText(error, fallback)}
    </span>
  );
}

/** Add one person to a group: Bitbucket = member search per workspace or a pasted id, GitHub = typed login. */
function AddPerson({ group, account, workspaces }: { group: WatchedGroup; account: AccountView; workspaces: string[] }) {
  const add = useAddPerson();
  const [text, setText] = useState("");
  const [workspace, setWorkspace] = useState(workspaces[0] ?? "");
  const [q, setQ] = useState("");
  const bitbucket = account.forge === "bitbucket";
  const ws = workspaces.includes(workspace) ? workspace : (workspaces[0] ?? "");
  const members = useBitbucketMembers(account.id, bitbucket ? ws : "", q.trim());
  const have = new Set(group.people.map((p) => p.userId));
  const label = `Add to ${group.name}`;

  const submit = (input: { userId?: string; login?: string }) =>
    add.mutate({ groupId: group.id, ...input }, { onSuccess: () => setText("") });

  const onPaste = () => {
    const v = text.trim();
    if (v) submit(bitbucket ? { userId: v } : { login: v });
  };

  return (
    <div className="ph padd" data-prr={`${P}.add`}>
      <div className="pcap" data-text="secondary" data-prr={`${P}.add.caption`}>
        Add a person to <b data-prr={`${P}.add.caption.group`}>{group.name}</b>
      </div>
      {bitbucket && (
        <>
          <div style={{ display: "flex", gap: 6, alignItems: "center" }} data-prr={`${P}.add.search`}>
            {workspaces.length > 0 ? (
              <select
                aria-label={`Workspace for ${group.name}`}
                value={ws}
                onChange={(e) => setWorkspace(e.target.value)}
                data-ui="select"
                className="inp pin"
                data-prr={`${P}.add.workspace`}
              >
                {workspaces.map((w) => (
                  <option key={w} value={w} data-prr={`${P}.add.workspace.option`}>
                    {w}
                  </option>
                ))}
              </select>
            ) : (
              <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.add.no-workspace`}>
                Watch a Bitbucket repo first to search its workspace. You can still paste an id.
              </span>
            )}
            {workspaces.length > 0 && (
              <input
                className="inp pin"
                data-ui="input"
                aria-label={`Search members for ${group.name}`}
                placeholder="Search members by name"
                value={q}
                onChange={(e) => setQ(e.target.value)}
                style={{ flex: 1 }}
                data-prr={`${P}.add.query`}
              />
            )}
          </div>
          {members.isError && <Problem error={members.error} fallback="Member search failed." prr={`${P}.add.search-error`} />}
          {(members.data ?? []).slice(0, 8).map((m) => (
            <div key={m.userId} style={{ display: "flex", gap: 8, alignItems: "center" }} data-prr={`${P}.add.member`}>
              <span data-prr={`${P}.add.member.name`}>{m.displayName || m.login}</span>
              <span className="mono" data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.add.member.login`}>{m.login}</span>
              <span className="spacer" style={{ flex: 1 }} data-prr={`${P}.add.member.spacer`} />
              <button
                type="button"
                className="btn sm"
                data-ui="button"
                data-size="sm"
                aria-label={`Add ${m.displayName || m.login} to ${group.name}`}
                disabled={add.isPending || have.has(m.userId)}
                onClick={() => submit({ userId: m.userId })}
                data-prr={`${P}.add.member.add`}
              >
                {have.has(m.userId) ? "Added" : "Add"}
              </button>
            </div>
          ))}
        </>
      )}
      <form
        style={{ display: "flex", gap: 6, alignItems: "center" }}
        onSubmit={(e) => {
          e.preventDefault();
          onPaste();
        }}
        data-prr={`${P}.add.form`}
      >
        <input
          className="inp pin"
          data-ui="input"
          aria-label={bitbucket ? `Paste an id for ${group.name}` : `GitHub login for ${group.name}`}
          placeholder={bitbucket ? "or paste an account id or {uuid}" : "GitHub login"}
          value={text}
          onChange={(e) => setText(e.target.value)}
          style={{ flex: 1 }}
          data-prr={`${P}.add.input`}
        />
        <button type="submit" className="btn sm" data-ui="button" data-size="sm" aria-label={label} disabled={add.isPending || !text.trim()} data-prr={`${P}.add.submit`}>
          Add person
        </button>
      </form>
      <Problem error={add.error} fallback="Could not add the person." prr={`${P}.add.error`} />
    </div>
  );
}

function GroupBlock({ group, account, workspaces }: { group: WatchedGroup; account: AccountView; workspaces: string[] }) {
  const patch = usePatchGroup();
  const del = useDeleteGroup();
  const remove = useRemovePerson();
  const [name, setName] = useState(group.name);
  const [confirm, setConfirm] = useState(false);
  const [lastName, setLastName] = useState(group.name);
  if (group.name !== lastName) {
    setLastName(group.name);
    setName(group.name);
  }
  const commit = () => {
    const n = name.trim();
    if (n && n !== group.name) patch.mutate({ id: group.id, name: n });
    else setName(group.name);
  };

  return (
    <div data-forge={account.forge === "github" ? "gh" : "bb"} data-prr={`${P}.group`}>
      <div className="ph pgh" data-prr={`${P}.group.header`}>
        <input
          className="inp pin"
          data-ui="input"
          aria-label={`Name of group ${group.name}`}
          value={name}
          onChange={(e) => setName(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              commit();
            }
          }}
          style={{ width: 220, fontWeight: 600, flex: "none" }}
          data-prr={`${P}.group.name`}
        />
        <span className="chip" data-ui="chip" data-prr={`${P}.group.count`}>{group.people.length}</span>
        <span className="spacer" style={{ flex: 1 }} data-prr={`${P}.group.spacer`} />
        <span style={{ fontSize: 12 }} data-prr={`${P}.group.state`}>{group.enabled ? "On" : "Off"}</span>
        <Switch
          on={group.enabled}
          onChange={(v) => patch.mutate({ id: group.id, enabled: v })}
          label={`Watch group ${group.name}`}
          prr={`${P}.group.toggle`}
        />
        {confirm ? (
          <>
            <button
              type="button"
              className="btn sm danger"
              data-ui="button"
              data-variant="danger"
              data-size="sm"
              disabled={del.isPending}
              onClick={() => del.mutate(group.id)}
              data-prr={`${P}.group.delete-yes`}
            >
              Delete group
            </button>
            <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => setConfirm(false)} data-prr={`${P}.group.delete-no`}>
              Keep it
            </button>
          </>
        ) : (
          <button
            type="button"
            className="btn sm"
            data-ui="button"
            data-size="sm"
            aria-label={`Delete ${group.name}`}
            onClick={() => setConfirm(true)}
            data-prr={`${P}.group.delete`}
          >
            Delete
          </button>
        )}
      </div>
      <Problem error={patch.error ?? del.error} fallback="Could not change the group." prr={`${P}.group.error`} />
      <div className="pnest" data-prr={`${P}.group.members`}>
      {group.people.map((p, i) => (
        <div key={p.id} className="ph" data-alt={i % 2 === 1 ? "" : undefined} data-prr={`${P}.person`}>
          <span data-prr={`${P}.person.name`}>{p.displayName || p.login}</span>
          <span className="mono" data-text="secondary" style={{ fontSize: 12 }} data-prr={`${P}.person.login`}>{p.login}</span>
          <span className="spacer" style={{ flex: 1 }} data-prr={`${P}.person.spacer`} />
          <button
            type="button"
            className="btn sm"
            data-ui="button"
            data-size="sm"
            aria-label={`Remove ${p.displayName || p.login} from ${group.name}`}
            disabled={remove.isPending}
            onClick={() => remove.mutate({ groupId: group.id, personId: p.id })}
            data-prr={`${P}.person.remove`}
          >
            Remove
          </button>
        </div>
      ))}
      {group.people.length === 0 && (
        <div className="ph" data-text="secondary" data-prr={`${P}.group.empty`}>No people in this group yet.</div>
      )}
      <AddPerson group={group} account={account} workspaces={workspaces} />
      </div>
    </div>
  );
}

function NewGroup({ account }: { account: AccountView }) {
  const create = useCreateGroup();
  const [name, setName] = useState("");
  const submit = () => {
    const n = name.trim();
    if (n) create.mutate({ accountId: account.id, name: n }, { onSuccess: () => setName("") });
  };
  return (
    <div className="ph padd pnew" data-prr={`${P}.new`}>
      <form
        style={{ display: "flex", gap: 6 }}
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
        data-prr={`${P}.new.form`}
      >
        <input
          className="inp pin"
          data-ui="input"
          aria-label={`New group for ${account.login}`}
          placeholder="New group name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          style={{ flex: 1 }}
          data-prr={`${P}.new.input`}
        />
        <button type="submit" className="btn sm" data-ui="button" data-size="sm" aria-label={`Add group for ${account.login}`} disabled={create.isPending || !name.trim()} data-prr={`${P}.new.submit`}>
          + Add group
        </button>
      </form>
      <Problem error={create.error} fallback="Could not add the group." prr={`${P}.new.error`} />
    </div>
  );
}

/**
 * Watched people (M6b): named groups per forge account, each on or off, with their people.
 * Open PRs of people in an enabled group show in the inbox People section (decisions 152-168).
 */
export function PeopleTab() {
  const appState = useAppState();
  const groups = useWatchedGroups();
  const watched = useWatchedRepos();
  const accounts = appState.data?.accounts ?? [];
  const bitbucketWorkspaces = useMemo(
    () => [...new Set((watched.data ?? []).filter((w) => w.forge === "bitbucket").map((w) => w.owner))].sort(),
    [watched.data],
  );

  return (
    <>
      {accounts.map((account) => {
        const mine = (groups.data ?? []).filter((g) => g.accountId === account.id);
        return (
          <div key={account.id} className="card wide people" data-ui="card" data-forge={account.forge === "github" ? "gh" : "bb"} data-prr={`${P}.account`}>
            <div className="ch" data-ui="card-header" data-prr={`${P}.account.header`}>
              <ForgeLogo forge={account.forge} prr={`${P}.account.header.logo`} />
              <h2 data-prr={`${P}.account.header.title`}>{forgeName(account.forge)} · {account.login}</h2>
              <span className="chip" data-ui="chip" data-prr={`${P}.account.header.count`}>{mine.length}</span>
            </div>
            <div className="cb" style={{ gap: 0, padding: 0 }} data-prr={`${P}.account.body`}>
              <div className="ph" data-text="secondary" style={{ fontSize: 12.5 }} data-prr={`${P}.account.help`}>
                Open PRs of people in a group that is on show in the inbox, in the People section.
              </div>
              {mine.map((g) => (
                <GroupBlock key={g.id} group={g} account={account} workspaces={account.forge === "bitbucket" ? bitbucketWorkspaces : []} />
              ))}
              {mine.length === 0 && (
                <div className="ph" data-text="secondary" data-prr={`${P}.account.empty`}>No groups yet.</div>
              )}
              <NewGroup account={account} />
            </div>
          </div>
        );
      })}
      {accounts.length === 0 && (
        <div className="card wide" data-ui="card" data-prr={`${P}.none`}>
          <div className="cb" data-prr={`${P}.none.body`}>
            <span data-text="secondary" data-prr={`${P}.none.text`}>Connect an account first (Accounts tab). Groups belong to one account.</span>
          </div>
        </div>
      )}
    </>
  );
}
