import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  useAddBitbucketAccount,
  useAddGithubAccount,
  useAppState,
  useForgeRepos,
  useSetWatchedRepos,
  useSync,
  useWatchedRepos,
} from "../../api/hooks";
import type { Forge } from "../../generated/Forge";
import { useUiStore } from "../../keys/ui";
import "./connect.css";
import { StepAi } from "./StepAi";
import { StepGithub } from "./StepGithub";
import { StepRepos, parseSelectionKey, selectionKey } from "./StepRepos";

const LABELS = ["Connect your forges", "Pick repos", "Check AI engines"];
const PREFIX = ["connect", "connect-repos", "connect-ai"];

const messageOf = (e: unknown) => (e instanceof Error ? e.message : "Something went wrong.");

/** First-run wizard: connect GitHub and/or Bitbucket, pick repos, empty AI step (decision 75). */
export function ConnectPage() {
  const navigate = useNavigate();
  const uiStore = useUiStore();
  const appState = useAppState();
  const addAccount = useAddGithubAccount();
  const addBitbucket = useAddBitbucketAccount();
  const setWatched = useSetWatchedRepos();
  const sync = useSync();

  const [step, setStep] = useState(1);
  const [token, setToken] = useState("");
  const [bbEmail, setBbEmail] = useState("");
  const [bbToken, setBbToken] = useState("");
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<Set<string> | null>(null);
  const [savedKey, setSavedKey] = useState<string | null>(null);
  const [savedLogin, setSavedLogin] = useState<string | undefined>();
  const [savedBbLogin, setSavedBbLogin] = useState<string | undefined>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<{ forge: Forge | "any"; message: string } | undefined>();
  const synced = useRef(false);

  // The top bar shows "Step N of 3" (first-run bar, as in the mockup).
  useEffect(() => {
    uiStore.setConnectStep(step);
  }, [uiStore, step]);

  const account = appState.data?.accounts.find((a) => a.forge === "github") ?? undefined;
  const bbAccount = appState.data?.accounts.find((a) => a.forge === "bitbucket") ?? undefined;
  const login = savedLogin ?? account?.login;
  const bbLogin = savedBbLogin ?? bbAccount?.login;
  const hasAccount = login !== undefined;
  const hasBitbucket = bbLogin !== undefined;
  const bbTyped = bbEmail.trim() !== "" && bbToken.trim() !== "";

  // GitHub is the default; with only Bitbucket connected, its repo call would just fail.
  const ghRepos = useForgeRepos("github", step >= 2 && (hasAccount || !hasBitbucket));
  const bbRepos = useForgeRepos("bitbucket", step >= 2 && hasBitbucket);
  const groups = useMemo(
    () => (ghRepos.data || bbRepos.data ? [...(ghRepos.data ?? []), ...(bbRepos.data ?? [])] : undefined),
    [ghRepos.data, bbRepos.data],
  );
  const reposLoading = groups === undefined && (ghRepos.isFetching || bbRepos.isFetching);
  const reposError = ghRepos.error?.message ?? bbRepos.error?.message;

  const watched = useWatchedRepos(step >= 2);
  const watchedSettled = watched.isSuccess || watched.isError;
  // Wait for every forge that is loading, so the suggested repos of both are known.
  const reposSettled = groups !== undefined && !ghRepos.isFetching && !bbRepos.isFetching;

  // Already watched repos start ticked; with none, the suggested ones are.
  useEffect(() => {
    if (selected === null && reposSettled && watchedSettled) {
      const current = (watched.data ?? []).filter((w) => w.enabled).map(selectionKey);
      setSelected(
        new Set(
          current.length > 0
            ? current
            : (groups ?? [])
                .flatMap((g) => g.repos.map((r) => ({ ...r, forge: g.forge })))
                .filter((r) => r.suggested)
                .map(selectionKey),
        ),
      );
    }
  }, [groups, reposSettled, watched.data, watchedSettled, selected]);

  const toggle = useCallback((key: string) => {
    setSelected((prev) => {
      const next = new Set(prev ?? []);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }, []);

  const setKey = (s: Set<string>) => [...s].sort().join("|");

  /** Save the tokens that are typed (GitHub, then Bitbucket). Returns false when one failed. */
  const saveAccount = async (): Promise<boolean> => {
    if (token.trim() !== "") {
      try {
        const saved = await addAccount.mutateAsync(token.trim());
        setSavedLogin(saved?.login ?? savedLogin);
        setToken("");
      } catch (e) {
        setError({ forge: "github", message: messageOf(e) });
        return false;
      }
    }
    if (bbTyped) {
      try {
        const saved = await addBitbucket.mutateAsync({ email: bbEmail.trim(), token: bbToken.trim() });
        setSavedBbLogin(saved?.login ?? savedBbLogin);
        setBbToken("");
      } catch (e) {
        setError({ forge: "bitbucket", message: messageOf(e) });
        return false;
      }
    }
    return true;
  };

  /** PUT watched repos, then start a sync. Returns false when it failed. */
  const saveRepos = async (): Promise<boolean> => {
    if (selected === null) return true;
    const key = setKey(selected);
    if (key === savedKey) return true;
    try {
      await setWatched.mutateAsync({ repos: [...selected].sort().map(parseSelectionKey) });
      setSavedKey(key);
      await sync.mutateAsync();
      synced.current = true;
      return true;
    } catch (e) {
      setError({ forge: "any", message: messageOf(e) });
      return false;
    }
  };

  const run = async (job: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setError(undefined);
    try {
      await job();
    } finally {
      setBusy(false);
    }
  };

  const goInbox = () => void navigate({ to: "/inbox" });

  const finish = () =>
    run(async () => {
      if (!(await saveAccount())) return;
      if (!(await saveRepos())) return;
      if (!synced.current) {
        try {
          await sync.mutateAsync();
          synced.current = true;
        } catch (e) {
          setError({ forge: "any", message: messageOf(e) });
          return;
        }
      }
      goInbox();
    });

  const canNext = step !== 1 || token.trim() !== "" || hasAccount || bbTyped || hasBitbucket;

  const next = () =>
    run(async () => {
      if (step === 1) {
        if (!canNext || !(await saveAccount())) return;
        setStep(2);
      } else if (step === 2) {
        if (!(await saveRepos())) return;
        setStep(3);
      } else {
        await finish();
      }
    });

  const back = () => {
    if (step > 1 && !busy) {
      setError(undefined);
      setStep(step - 1);
    }
  };

  const skip = () => {
    if (busy) return;
    setError(undefined);
    if (step < 3) setStep(step + 1);
    else goInbox();
  };

  // Enter next, Mod+Enter finish, Esc back. Latest closures through a ref.
  const keysRef = useRef({ next, finish, back });
  keysRef.current = { next, finish, back };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || e.repeat) return;
      const { paletteOpen, shortcutsOpen } = uiStore.getState();
      if (paletteOpen || shortcutsOpen) return;
      const target = e.target as HTMLElement | null;
      const onControl = target instanceof HTMLButtonElement || target instanceof HTMLAnchorElement;
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
        e.preventDefault();
        void keysRef.current.finish();
      } else if (e.key === "Enter" && !e.shiftKey && !e.altKey && !onControl) {
        e.preventDefault();
        void keysRef.current.next();
      } else if (e.key === "Escape") {
        keysRef.current.back();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [uiStore]);

  const P = PREFIX[step - 1];
  const nextLabel = step === 1 ? "Next: pick repos" : step === 2 ? "Next: check AI engines" : "Finish and open inbox";

  return (
    <section className="wiz" aria-label="Set up prr" data-surface="panel" data-prr={`${P}.panel`}>
      <div className="steps" role="list" data-prr={`${P}.steps`}>
        {LABELS.map((label, i) => {
          const n = i + 1;
          const state = n < step ? "done" : n === step ? "current" : undefined;
          return (
            <div
              key={label}
              className={n < step ? "done" : n === step ? "now" : undefined}
              role="listitem"
              {...(state ? { "data-state": state } : {})}
              {...(n === step ? { "data-current": true, "aria-current": "step" as const } : {})}
              data-prr={`${P}.steps.step`}
            >
              <span className="n" data-prr={`${P}.steps.step.number`}>{n < step ? "✓" : n}</span>
              <span data-prr={`${P}.steps.step.label`}>{label}</span>
            </div>
          );
        })}
      </div>

      <div className="wb" data-prr={`${P}.body`}>
        {step === 1 && (
          <StepGithub
            token={token}
            onToken={(t) => {
              setToken(t);
              setError(undefined);
            }}
            login={login}
            saveError={error?.forge === "github" ? error.message : undefined}
            bb={{
              email: bbEmail,
              token: bbToken,
              onEmail: (v) => {
                setBbEmail(v);
                setError(undefined);
              },
              onToken: (v) => {
                setBbToken(v);
                setError(undefined);
              },
              login: bbLogin,
              saveError: error?.forge === "bitbucket" ? error.message : undefined,
            }}
          />
        )}
        {step === 2 && (
          <StepRepos
            groups={groups}
            loading={reposLoading}
            error={reposError}
            onRetry={() => {
              void ghRepos.refetch();
              if (hasBitbucket) void bbRepos.refetch();
            }}
            selected={selected ?? new Set()}
            onToggle={toggle}
            search={search}
            onSearch={setSearch}
            saveError={error?.message}
          />
        )}
        {step === 3 && <StepAi login={login ?? bbLogin} repoCount={selected?.size ?? appState.data?.watchedRepoCount ?? 0} error={error?.message} />}
      </div>

      <div className="wf" data-prr={`${P}.footer`}>
        <button type="button" className="btn" data-ui="button" data-variant="text" onClick={skip} data-prr={`${P}.footer.skip`}>{step === 1 ? "Skip Bitbucket" : "Skip"}</button>
        <span className="spacer" style={{ flex: 1 }} data-prr={`${P}.footer.spacer`} />
        <button
          type="button"
          className="btn"
          data-ui="button"
          disabled={step === 1 || busy}
          {...(step === 1 ? { "data-disabled": true, "aria-disabled": true } : {})}
          onClick={back}
          data-prr={`${P}.footer.back`}
        >
          Back{step > 1 && <> <span className="kbd" data-ui="keycap" data-prr={`${P}.footer.back.key`}>Esc</span></>}
        </button>
        <button
          type="button"
          className="btn primary"
          data-ui="button"
          data-variant="primary"
          disabled={!canNext || busy}
          onClick={() => void next()}
          data-prr={step === 3 ? `${P}.footer.finish` : `${P}.footer.next`}
        >
          {busy ? "Saving…" : nextLabel}{" "}
          <span className="kbd" data-ui="keycap" data-prr={step === 3 ? `${P}.footer.finish.key` : `${P}.footer.next.key`}>{step === 3 ? "⌘↵" : "⏎"}</span>
        </button>
      </div>
    </section>
  );
}
