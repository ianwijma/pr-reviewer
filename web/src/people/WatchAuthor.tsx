import { useState } from "react";
import { useAppState } from "../api/hooks";
import { useAddPerson, useWatchedGroups } from "../api/people";
import type { Author } from "../generated/Author";
import type { PrRef } from "../generated/PrRef";

/**
 * The id the forge needs to watch a PR author: GitHub takes the login, Bitbucket the opaque
 * account id (decision 157/158). `null` = the PR carries no usable id (Bitbucket author without one).
 */
export function authorWatchId(forge: PrRef["forge"], author: Author): AddTarget | null {
  if (forge === "github") return author.login ? { login: author.login } : null;
  return author.id ? { userId: author.id } : null;
}

type AddTarget = { userId: string } | { login: string };

/**
 * "Watch author": pick one of the account's groups and add the PR author to it
 * (inbox row key `w`, review header `⋯` menu). Errors from the API show inline.
 */
export function WatchAuthorList({
  pr,
  author,
  onDone,
  prr,
}: {
  pr: Pick<PrRef, "forge" | "host">;
  author: Author;
  onDone: () => void;
  /** `data-prr` prefix of the host surface. */
  prr: string;
}) {
  const state = useAppState();
  const groups = useWatchedGroups();
  const add = useAddPerson();
  const [added, setAdded] = useState<string | null>(null);
  const account = (state.data?.accounts ?? []).find((a) => a.forge === pr.forge && a.host === pr.host);
  const mine = (groups.data ?? []).filter((g) => g.accountId === account?.id);
  const target = authorWatchId(pr.forge, author);
  const name = author.displayName || author.login;

  const pick = (groupId: number, groupName: string) => {
    if (!target) return;
    add.mutate(
      { groupId, ...target },
      {
        onSuccess: () => {
          setAdded(groupName);
          window.setTimeout(onDone, 700);
        },
      },
    );
  };

  return (
    <div className="flex flex-col gap-1" role="group" aria-label={`Watch ${name}`} data-prr={`${prr}.watch`}>
      <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${prr}.watch.title`}>
        Watch {name} in group
      </span>
      {!target && (
        <span data-ui="notice" data-tone="warn" style={{ padding: "4px 8px" }} data-prr={`${prr}.watch.noid`}>
          This PR has no id for its author. Add them in Settings, People.
        </span>
      )}
      {target && mine.length === 0 && (
        <span data-text="secondary" style={{ fontSize: 12 }} data-prr={`${prr}.watch.empty`}>
          No groups yet. Make one in Settings, People.
        </span>
      )}
      {target &&
        mine.map((g) => (
          <button
            key={g.id}
            type="button"
            className="btn sm"
            data-ui="button"
            data-size="sm"
            disabled={add.isPending || added !== null}
            onClick={() => pick(g.id, g.name)}
            data-prr={`${prr}.watch.group`}
          >
            {g.name}
            {!g.enabled && <span data-text="secondary"> (off)</span>}
          </button>
        ))}
      {added && (
        <span role="status" data-ui="notice" data-tone="good" style={{ padding: "4px 8px" }} data-prr={`${prr}.watch.done`}>
          Added to {added}.
        </span>
      )}
      {add.error && (
        <span role="alert" data-ui="notice" data-tone="bad" style={{ padding: "4px 8px" }} data-prr={`${prr}.watch.error`}>
          {add.error instanceof Error ? add.error.message : "Could not add the person."}
        </span>
      )}
    </div>
  );
}
