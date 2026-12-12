import { useMemo, useState } from "react";
import { useCancelJob, useEngines, useJobs, usePauseQueue, useResumeQueue, useRetryJob } from "../../api/ai";
import { ENGINE_LABEL, ENGINES, engineProblem, useAiSettings } from "../../api/aiChoice";
import { useInbox } from "../../api/hooks";
import type { AiJobSummary } from "../../generated/AiJobSummary";
import { useKeyHandlers, useScope } from "../../keys/KeysProvider";
import { displayKeys } from "../../keys/registry";
import { useUiStore } from "../../keys/ui";
import { useNow } from "../../shell/time";
import { ForgeLogo } from "../inbox/ForgeLogo";
import "./ai.css";
import { JobDrawer } from "./JobDrawer";
import { KIND_LABEL, MODE_LABEL, STATE_LABEL, STATE_TONE, cost, duration, engineModel, prLabel, queuePositions, tokens } from "./jobFormat";
import { StartAiDialog } from "./StartAiDialog";

const HEADERS: ReadonlyArray<[string, boolean]> = [
  ["Pull request", false],
  ["Kind", false],
  ["Engine", false],
  ["Mode", false],
  ["State", false],
  ["Time", true],
  ["Tokens", true],
  ["Cost", true],
];

/** AI jobs panel (ai-jobs.html): header numbers, the jobs table and the detail drawer. */
export function JobsPage() {
  useScope("jobs");
  const ui = useUiStore();
  const jobs = useJobs();
  const engines = useEngines();
  const inbox = useInbox();
  const { ai } = useAiSettings();
  const cancel = useCancelJob();
  const retry = useRetryJob();
  const pause = usePauseQueue();
  const resume = useResumeQueue();
  const now = useNow(1000);

  const list = useMemo(() => jobs.data ?? [], [jobs.data]);
  const prs = useMemo(() => new Map((inbox.data?.prs ?? []).map((p) => [p.prKey, p])), [inbox.data]);
  const positions = useMemo(() => queuePositions(list), [list]);

  const [cur, setCur] = useState(0);
  const [openId, setOpenId] = useState<number | null>(null);
  const [again, setAgain] = useState<AiJobSummary | null>(null);

  const idx = Math.max(0, Math.min(cur, list.length - 1));
  const focused: AiJobSummary | undefined = list[idx];
  const open = list.find((j) => j.id === openId);

  const running = list.filter((j) => j.state === "running").length;
  const queued = list.filter((j) => j.state === "queued");
  const nextQueued = queued.find((j) => positions.get(j.id) === 1);
  const limit = ai?.maxConcurrent ?? 2;
  const pausedAll = engines.data?.pausedAll ?? false;
  const runsToday = engines.data?.runsToday;

  const doCancel = (j: AiJobSummary | undefined) => {
    if (j && (j.state === "queued" || j.state === "running")) cancel.mutate(j.id);
  };
  const doRetry = (j: AiJobSummary) => retry.mutate(j.id);
  const togglePause = () => (pausedAll ? resume.mutate(undefined) : pause.mutate(undefined));

  useKeyHandlers({
    "jobs.next": () => setCur(Math.min(list.length - 1, idx + 1)),
    "jobs.prev": () => setCur(Math.max(0, idx - 1)),
    "jobs.open": () => focused && setOpenId(focused.id),
    "jobs.cancel": () => doCancel(focused),
    "jobs.pause": togglePause,
    // Esc: an overlay first (palette, shortcuts, the confirm), else the drawer.
    "overlay.close": () => {
      if (ui.closeTop() || again) return;
      setOpenId(null);
    },
  });

  const openJob = (j: AiJobSummary, i: number) => {
    setCur(i);
    setOpenId(j.id);
  };

  const failed = jobs.isError && !jobs.data;

  return (
    <>
      <section className="jobs" aria-label="AI jobs" data-ui="scroll" data-surface="panel" data-prr="ai-jobs.panel">
        <div className="jh" data-ui="panel-header" data-prr="ai-jobs.header">
          <h1 data-prr="ai-jobs.header.title">AI jobs</h1>
          <span className="chip" data-ui="chip" data-prr="ai-jobs.header.count">
            {list.length} {list.length === 1 ? "job" : "jobs"}
          </span>
          <span className="spacer" style={{ flex: 1 }} data-prr="ai-jobs.header.spacer" />
          <button
            type="button"
            className="btn sm"
            data-ui="button"
            data-size="sm"
            disabled={pause.isPending || resume.isPending}
            onClick={togglePause}
            data-prr="ai-jobs.header.pause"
          >
            {pausedAll ? "Resume queue" : "Pause queue"} <span className="kbd" data-ui="keycap" data-prr="ai-jobs.header.pause.key">{displayKeys("Shift+P")}</span>
          </button>
        </div>
        <div className="sum" data-prr="ai-jobs.summary">
          <div className="tl" data-ui="tile" data-prr="ai-jobs.summary.item">
            <span data-text="secondary" className="sub" data-prr="ai-jobs.summary.item.label">Concurrency</span>
            <b data-prr="ai-jobs.summary.item.value">{running} of {limit} running</b>
            <span data-text="secondary" className="sub" data-prr="ai-jobs.summary.item.detail">
              {pausedAll ? "Queue paused" : `Runs up to ${limit} at a time`}
            </span>
          </div>
          <div className="tl" data-ui="tile" data-prr="ai-jobs.summary.item">
            <span data-text="secondary" className="sub" data-prr="ai-jobs.summary.item.label">Queue</span>
            <b data-prr="ai-jobs.summary.item.value">{queued.length} waiting</b>
            <span data-text="secondary" className="sub" data-prr="ai-jobs.summary.item.detail">
              {nextQueued ? `Next: ${prLabel(nextQueued.prKey, prs.get(nextQueued.prKey)).ref}` : "Nothing waiting"}
            </span>
          </div>
          <div className="tl" data-ui="tile" data-prr="ai-jobs.summary.item">
            <span data-text="secondary" className="sub" data-prr="ai-jobs.summary.item.label">Uses today</span>
            <b data-prr="ai-jobs.summary.item.value">
              {runsToday === undefined ? "…" : `${runsToday} ${runsToday === 1 ? "run" : "runs"} today`}
            </b>
            <span data-text="secondary" className="sub" data-prr="ai-jobs.summary.item.detail">No daily cap</span>
          </div>
          <div className="tl" data-ui="tile" data-prr="ai-jobs.summary.item">
            <span data-text="secondary" className="sub" data-prr="ai-jobs.summary.item.label">Engine health</span>
            {ENGINES.map((e) => {
              const s = engines.data?.engines.find((x) => x.engine === e);
              const problem = engineProblem(s);
              const tone = !s ? "" : problem ? "bad" : s.paused ? "warn" : "";
              return (
                <div className="eh" key={e} data-prr="ai-jobs.summary.engine">
                  <i className={`dot${tone ? ` ${tone}` : ""}`} data-ui="dot" data-tone={tone || undefined} data-prr="ai-jobs.summary.engine.dot" />
                  <b style={{ fontSize: 12.5 }} data-prr="ai-jobs.summary.engine.name">{ENGINE_LABEL[e]}</b>
                  <span data-text="secondary" data-prr="ai-jobs.summary.engine.detail">
                    {!s
                      ? "checking…"
                      : problem
                        ? problem.replace(`${ENGINE_LABEL[e]} `, "")
                        : `${s.detect.version ? `v${s.detect.version.replace(/^v/, "")}` : "installed"} · logged in${s.paused ? " · paused" : ""}`}
                  </span>
                </div>
              );
            })}
          </div>
        </div>
        <div className="tw" data-prr="ai-jobs.table-wrap">
          {failed ? (
            <div className="m-3 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr="ai-jobs.table.error">
              <b data-prr="ai-jobs.table.error.title">Could not load the AI jobs.</b>{" "}
              <span data-prr="ai-jobs.table.error.message">{jobs.error instanceof Error ? jobs.error.message : "Unknown error"}</span>{" "}
              <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={() => void jobs.refetch()} data-prr="ai-jobs.table.error.action">
                Retry
              </button>
            </div>
          ) : jobs.data && list.length === 0 ? (
            <div className="emp" data-ui="empty" data-prr="ai-jobs.table.empty">
              No AI jobs yet. Start one from the inbox or a PR.
            </div>
          ) : (
            <table className="t" data-ui="table" data-prr="ai-jobs.table">
              <thead data-prr="ai-jobs.table.head">
                <tr data-prr="ai-jobs.table.head.row">
                  {HEADERS.map(([h, num]) => (
                    <th key={h} className={num ? "num" : undefined} data-prr="ai-jobs.table.head.cell">{h}</th>
                  ))}
                </tr>
              </thead>
              <tbody data-prr="ai-jobs.table.body">
                {list.map((j, i) => {
                  const l = prLabel(j.prKey, prs.get(j.prKey));
                  const pos = positions.get(j.id);
                  const ran = duration(j.startedAt, j.finishedAt, now);
                  const tok = tokens(j);
                  const money = cost(j);
                  const dash = (v: string | null) => v ?? "–";
                  return (
                    <tr
                      key={j.id}
                      data-alt={i % 2 === 1 ? "" : undefined}
                      data-current={i === idx ? "" : undefined}
                      aria-selected={i === idx}
                      className="jobrow"
                      onClick={() => openJob(j, i)}
                      data-job={j.id}
                      data-prr="ai-jobs.table.row"
                    >
                      <td className="pr" data-ui="cell" data-first data-prr="ai-jobs.table.cell">
                        <ForgeLogo forge={l.forge} prr="ai-jobs.table.forge" />
                        <span className="mono" data-prr="ai-jobs.table.ref">{l.ref}</span>
                        <span className="ttl" data-prr="ai-jobs.table.title">{l.title}</span>
                      </td>
                      <td data-ui="cell" data-prr="ai-jobs.table.cell">{KIND_LABEL[j.kind]}</td>
                      <td data-ui="cell" data-prr="ai-jobs.table.cell">{engineModel(j)}</td>
                      <td data-ui="cell" data-prr="ai-jobs.table.cell">{MODE_LABEL[j.mode] ?? MODE_LABEL.api}</td>
                      <td data-ui="cell" data-prr="ai-jobs.table.cell">
                        <span className={`chip ${STATE_TONE[j.state]}`} data-ui="chip" data-tone={STATE_TONE[j.state]} data-prr="ai-jobs.table.state">
                          {STATE_LABEL[j.state]}
                          {pos ? ` #${pos}` : ""}
                        </span>
                        {(j.state === "failed" || j.state === "cancelled") && (
                          <>
                            {" "}
                            <button
                              type="button"
                              className="btn sm"
                              data-ui="button"
                              data-size="sm"
                              onClick={(e) => {
                                e.stopPropagation();
                                doRetry(j);
                              }}
                              data-prr="ai-jobs.table.retry"
                            >
                              Retry
                            </button>
                          </>
                        )}
                      </td>
                      <td className="num" data-ui="cell" data-text={ran ? undefined : "tertiary"} data-prr="ai-jobs.table.cell">{dash(ran)}</td>
                      <td className="num" data-ui="cell" data-text={tok ? undefined : "tertiary"} data-prr="ai-jobs.table.cell">{dash(tok)}</td>
                      <td className="num" data-ui="cell" data-last data-text={money ? undefined : "tertiary"} data-prr="ai-jobs.table.cell">{dash(money)}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </div>
      </section>

      {open && (
        <JobDrawer
          job={open}
          label={prLabel(open.prKey, prs.get(open.prKey))}
          canRunAgain={prs.has(open.prKey)}
          now={now}
          busy={cancel.isPending || retry.isPending}
          onClose={() => setOpenId(null)}
          onCancel={() => doCancel(open)}
          onRetry={() => doRetry(open)}
          onRunAgain={() => setAgain(open)}
        />
      )}

      {again && prs.get(again.prKey) && (
        <StartAiDialog prs={[prs.get(again.prKey)!]} origin="pr" rerun={[again.prKey]} onClose={() => setAgain(null)} />
      )}
    </>
  );
}
