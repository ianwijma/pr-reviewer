import { useNavigate } from "@tanstack/react-router";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  useAddGithubAccount,
  useAppState,
  useGithubRepos,
  useSetWatchedRepos,
  useSync,
  useWatchedRepos,
} from "../../api/hooks";
import { useUiStore } from "../../keys/ui";
import "./connect.css";
import { StepAi } from "./StepAi";
import { StepGithub } from "./StepGithub";
import { StepRepos, repoKey } from "./StepRepos";

const LABELS = ["Connect your forges", "Pick repos", "Check AI engines"];
const PREFIX = ["connect", "connect-repos", "connect-ai"];

const messageOf = (e: unknown) => (e instanceof Error ? e.message : "Something went wrong.");

/** First-run wizard: connect GitHub, pick repos, empty AI step (decision 75). */
export function ConnectPage() {
  const navigate = useNavigate();
  const uiStore = useUiStore();
  const appState = useAppState();
  const addAccount = useAddGithubAccount();
  const setWatched = useSetWatchedRepos();
  const sync = useSync();

  const [step, setStep] = useState(1);
  const [token, setToken] = useState("");
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<Set<string> | null>(null);
  const [savedKey, setSavedKey] = useState<string | null>(null);
  const [savedLogin, setSavedLogin] = useState<string | undefined>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | undefined>();
  const synced = useRef(false);

  // The top bar shows "Step N of 3" (first-run bar, as in the mockup).
  useEffect(() => {
    uiStore.setConnectStep(step);
  }, [uiStore, step]);

  const repos = useGithubRepos(step >= 2);
  const account =
    appState.data?.accounts.find((a) => a.forge === "github") ?? undefined;
  const login = savedLogin ?? account?.login;
  const hasAccount = login !== undefined;

  const watched = useWatchedRepos(step >= 2);
  const watchedSettled = watched.isSuccess || watched.isError;

  // Already watched repos start ticked; with none, the suggested ones are.
  useEffect(() => {
    if (selected === null && repos.data && watchedSettled) {
      const current = (watched.data ?? []).filter((w) => w.enabled).map(repoKey);
      setSelected(
        new Set(
          current.length > 0
            ? current
            : repos.data.flatMap((g) => g.repos).filter((r) => r.suggested).map(repoKey),
        ),
      );
    }
  }, [repos.data, watched.data, watchedSettled, selected]);

  const toggle = useCallback((key: string) => {
    setSelected((prev) => {
      const next = new Set(prev ?? []);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }, []);

  const selectionKey = (s: Set<string>) => [...s].sort().join("|");

  /** Save the token if one is typed. Returns false when it failed. */
  const saveAccount = async (): Promise<boolean> => {
    if (token.trim() === "") return true;
    try {
      const saved = await addAccount.mutateAsync(token.trim());
      setSavedLogin(saved?.login ?? savedLogin);
      setToken("");
      return true;
    } catch (e) {
      setError(messageOf(e));
      return false;
    }
  };

  /** PUT watched repos, then start a sync. Returns false when it failed. */
  const saveRepos = async (): Promise<boolean> => {
    if (selected === null) return true;
    const key = selectionKey(selected);
    if (key === savedKey) return true;
    try {
      await setWatched.mutateAsync({
        repos: [...selected].sort().map((k) => {
          const i = k.indexOf("/");
          return { owner: k.slice(0, i), name: k.slice(i + 1) };
        }),
      });
      setSavedKey(key);
      await sync.mutateAsync();
      synced.current = true;
      return true;
    } catch (e) {
      setError(messageOf(e));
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
          setError(messageOf(e));
          return;
        }
      }
      goInbox();
    });

  const canNext = step !== 1 || token.trim() !== "" || hasAccount;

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
            saveError={error}
          />
        )}
        {step === 2 && (
          <StepRepos
            groups={repos.data}
            loading={repos.isPending && repos.fetchStatus !== "idle"}
            error={repos.error ? repos.error.message : undefined}
            onRetry={() => void repos.refetch()}
            selected={selected ?? new Set()}
            onToggle={toggle}
            search={search}
            onSearch={setSearch}
            saveError={error}
          />
        )}
        {step === 3 && <StepAi login={login} repoCount={selected?.size ?? appState.data?.watchedRepoCount ?? 0} error={error} />}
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
