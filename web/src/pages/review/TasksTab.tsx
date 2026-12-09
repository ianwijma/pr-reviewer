import { useEffect, useImperativeHandle, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { useCreateTask, useDeleteTask, useUpdateTask } from "../../api/tagsTasks";
import type { PrDetail } from "../../generated/PrDetail";
import type { Task } from "../../generated/Task";
import { displayKeys } from "../../keys/registry";
import { relativeAgo } from "../../shell/time";
import { useRegisterComposer } from "./context";
import { openTasks, quoteText, resolvedTasks, taskComment, type ReviewTab } from "./model";
import { ActionLink, Avatar } from "./parts";

/** What the review page's keys do on the Tasks tab (`j` `k`, Shift+X, `e`). */
export interface TasksActions {
  move: (delta: 1 | -1) => void;
  toggle: () => void;
  edit: () => void;
}

/** A request to open the new-task form: from `g t`, "New task" or a comment's "Create task". */
export interface TaskRequest {
  token: number;
  commentId?: string;
  /** "Go to task": no form, this task becomes the current row. */
  focusId?: string;
}

const errorText = (e: unknown) => (e instanceof Error ? e.message : "Unknown error");
const isTemp = (t: Task) => t.id.startsWith("tmp-");

function TaskForm({
  mode,
  kind,
  initialBody = "",
  context,
  note,
  onSubmit,
  onCancel,
  onUnlink,
}: {
  mode: "create" | "edit";
  kind: "comment" | "pr";
  initialBody?: string;
  /** The linked comment as one line (create from a comment). */
  context?: string;
  note?: string;
  onSubmit: (body: string) => void;
  onCancel: () => void;
  onUnlink?: () => void;
}) {
  const [body, setBody] = useState(initialBody);
  const ref = useRef<HTMLTextAreaElement>(null);
  useRegisterComposer();
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  }, []);
  const empty = body.trim() === "";
  const submit = () => {
    if (!empty) onSubmit(body.trim());
  };
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onCancel();
    } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      e.stopPropagation();
      submit();
    }
  };
  const label = mode === "create" ? "Create task" : "Save";
  return (
    <div className="tcom" data-ui="inline-comment" data-link={kind} data-mode={mode === "edit" ? "edit" : undefined} data-prr="review.tasks.composer">
      <div className="h" data-prr="review.tasks.composer.header">
        <b data-prr="review.tasks.composer.header.title">{mode === "create" ? "New task" : "Edit task"}</b>
        <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="review.tasks.composer.header.kind">{kind === "comment" ? "On comment" : "On the PR"}</span>
        <span className="spacer" data-prr="review.tasks.composer.header.spacer" />
        <span className="kbd" data-ui="keycap" data-prr="review.tasks.composer.header.key">Esc</span>
      </div>
      {context && (
        <div className="ctx" data-ui="quote" data-prr="review.tasks.composer.context">
          <span className="qq" data-prr="review.tasks.composer.context.text">{context}</span>
          {onUnlink && (
            <button type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" style={{ height: 20, padding: "0 6px" }} onClick={onUnlink} data-prr="review.tasks.composer.context.unlink">
              Unlink
            </button>
          )}
        </div>
      )}
      <div className="ta" data-ui="field" data-prr="review.tasks.composer.input">
        <textarea
          ref={ref}
          value={body}
          rows={2}
          placeholder="What needs to be done?"
          aria-label={mode === "create" ? "New task" : "Edit task"}
          onChange={(e) => setBody(e.target.value)}
          onKeyDown={onKeyDown}
          data-prr="review.tasks.composer.input.field"
        />
      </div>
      <div className="acts" data-prr="review.tasks.composer.actions">
        <button
          type="button"
          className="btn sm primary"
          data-ui="button"
          data-variant="primary"
          data-size="sm"
          disabled={empty}
          data-disabled={empty ? "" : undefined}
          aria-disabled={empty}
          onClick={submit}
          data-prr={mode === "create" ? "review.tasks.composer.actions.create" : "review.tasks.composer.actions.save"}
        >
          {label}{" "}
          <span className="kbd" data-ui="keycap" data-prr={`${mode === "create" ? "review.tasks.composer.actions.create" : "review.tasks.composer.actions.save"}.key`}>
            {displayKeys("$mod+Enter")}
          </span>
        </button>
        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onCancel} data-prr="review.tasks.composer.actions.cancel">Cancel</button>
        <span className="spacer" data-prr="review.tasks.composer.actions.spacer" />
        {note && <span data-text="secondary" style={{ fontSize: 12 }} data-prr="review.tasks.composer.actions.note">{note}</span>}
      </div>
    </div>
  );
}

function TaskRow({
  task,
  detail,
  now,
  current,
  saving,
  confirming,
  onCurrent,
  onToggle,
  onEdit,
  onAskDelete,
  onDelete,
  onCancelDelete,
  onGoTo,
}: {
  task: Task;
  detail: PrDetail;
  now: number;
  current: boolean;
  saving: boolean;
  confirming: boolean;
  onCurrent: () => void;
  onToggle: () => void;
  onEdit: () => void;
  onAskDelete: () => void;
  onDelete: () => void;
  onCancelDelete: () => void;
  onGoTo: (commentId: string, threadId?: string) => void;
}) {
  const resolved = task.state !== "open";
  const link = taskComment(detail, task.commentId);
  const kind = task.commentId ? "comment" : "pr";
  const who = resolved && task.resolvedBy ? task.resolvedBy : task.author;
  const whoMine = who.login === detail.viewer;
  const when = Date.parse(resolved && task.resolvedAt ? task.resolvedAt : task.createdAt);
  const name = whoMine ? "you" : who.login;
  const busy = saving || isTemp(task);
  return (
    <>
      <div
        className="tk"
        data-ui="palette-item"
        data-current={current ? "" : undefined}
        data-state={resolved ? "resolved" : "open"}
        data-link={kind}
        data-saving={busy ? "" : undefined}
        data-task-id={task.id}
        onClick={onCurrent}
        data-prr="review.tasks.item"
      >
        <span
          className="cb"
          data-ui="checkbox"
          data-checked={resolved ? "" : undefined}
          role="checkbox"
          aria-checked={resolved}
          aria-label={resolved ? "Reopen task" : "Resolve task"}
          tabIndex={0}
          onClick={(e) => {
            e.stopPropagation();
            onCurrent();
            if (!busy) onToggle();
          }}
          onKeyDown={(e) => {
            if (e.key === " " || e.key === "Enter") {
              e.preventDefault();
              e.stopPropagation();
              if (!busy) onToggle();
            }
          }}
          data-prr="review.tasks.item.check"
        >
          {resolved && <span data-prr="review.tasks.item.check.mark">✓</span>}
        </span>
        <div className="tx" data-text={resolved ? "secondary" : undefined} data-prr="review.tasks.item.text">{task.body}</div>
        {current && !busy && !confirming && (
          <div className="acts" data-prr="review.tasks.item.actions">
            {resolved ? (
              <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onToggle} data-prr="review.tasks.item.actions.reopen">
                Reopen <span className="kbd" data-ui="keycap" data-prr="review.tasks.item.actions.reopen.key">{displayKeys("Shift+X")}</span>
              </button>
            ) : (
              <>
                <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onToggle} data-prr="review.tasks.item.actions.resolve">
                  Resolve <span className="kbd" data-ui="keycap" data-prr="review.tasks.item.actions.resolve.key">{displayKeys("Shift+X")}</span>
                </button>
                <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={onEdit} data-prr="review.tasks.item.actions.edit">
                  Edit <span className="kbd" data-ui="keycap" data-prr="review.tasks.item.actions.edit.key">e</span>
                </button>
              </>
            )}
            <button type="button" className="btn sm danger" data-ui="button" data-variant="danger" data-size="sm" onClick={onAskDelete} data-prr="review.tasks.item.actions.delete">Delete</button>
          </div>
        )}
        <div className="meta" data-prr="review.tasks.item.meta">
          {busy ? (
            <span data-ui="status-text" data-tone="warn" data-prr="review.tasks.item.meta.saving">Saving…</span>
          ) : (
            <>
              <Avatar login={who.login} mine={whoMine} bot={who.isBot} prr="review.tasks.item.meta.avatar" />
              <span data-text="secondary" data-prr="review.tasks.item.meta.who">
                {resolved && task.resolvedBy ? "Resolved by " : ""}
                {name} · {relativeAgo(when, now)}
              </span>
            </>
          )}
          <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="review.tasks.item.meta.kind">{kind === "comment" ? "On comment" : "On the PR"}</span>
          {task.commentId && !busy && (
            <ActionLink prr="review.tasks.item.meta.link" onClick={() => onGoTo(task.commentId ?? "", link?.threadId)}>
              {link?.where ?? "PR comment"}
            </ActionLink>
          )}
        </div>
        {link && !resolved && (
          <div className="qt" data-ui="quote" data-prr="review.tasks.item.quote">
            {quoteText(link.comment)} · {link.comment.isMine || link.comment.author.login === detail.viewer ? "you" : link.comment.author.login}
          </div>
        )}
      </div>
      {confirming && (
        <div
          className="tk-notice"
          role="alertdialog"
          aria-label="Delete this task?"
          data-ui="notice"
          data-tone="bad"
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.preventDefault();
              e.stopPropagation();
              onCancelDelete();
            }
          }}
          data-prr="review.tasks.confirm"
        >
          <span data-prr="review.tasks.confirm.text">Delete this task? It is removed on Bitbucket for everyone and cannot be undone.</span>
          <div className="acts" data-prr="review.tasks.confirm.actions">
            <button type="button" className="btn sm danger" data-ui="button" data-variant="danger" data-size="sm" onClick={onDelete} data-prr="review.tasks.confirm.actions.delete">Delete task</button>
            <button type="button" autoFocus className="btn sm" data-ui="button" data-size="sm" onClick={onCancelDelete} data-prr="review.tasks.confirm.actions.cancel">
              Cancel <span className="kbd" data-ui="keycap" data-prr="review.tasks.confirm.actions.cancel.key">Esc</span>
            </button>
          </div>
        </div>
      )}
    </>
  );
}

/**
 * The Tasks tab (M4 spec 9, decision 102 variant B): open tasks first, resolved ones under a toggle,
 * new-task form, resolve / reopen, edit, delete. Every write is optimistic (the hooks in `api/tagsTasks`)
 * and a refusal rolls back with a banner. No disclosure note (decision 99).
 */
export function TasksTab({
  detail,
  prKey,
  now,
  onTab,
  request,
  onRequestHandled,
  actionsRef,
}: {
  detail: PrDetail;
  prKey: string;
  now: number;
  onTab: (t: ReviewTab) => void;
  request: TaskRequest | null;
  onRequestHandled: () => void;
  actionsRef: RefObject<TasksActions | null>;
}) {
  const create = useCreateTask(prKey);
  const update = useUpdateTask(prKey);
  const remove = useDeleteTask(prKey);
  const open = openTasks(detail.tasks);
  const done = resolvedTasks(detail.tasks);
  const [showDone, setShowDone] = useState(true);
  const [form, setForm] = useState<{ token: number; commentId?: string } | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const [currentId, setCurrentId] = useState<string | null>(null);
  const [saving, setSaving] = useState<ReadonlySet<string>>(new Set());
  const [failure, setFailure] = useState<{ text: string; retry: () => void } | null>(null);

  // A request from `g t`, "New task" or a comment's "Create task".
  useEffect(() => {
    if (!request) return;
    setEditingId(null);
    setConfirmId(null);
    if (request.focusId) {
      const id = request.focusId;
      setForm(null);
      setCurrentId(id);
      // A resolved task is in the list only while that list is shown.
      if (detail.tasks.some((t) => t.id === id && t.state !== "open")) setShowDone(true);
      window.setTimeout(() => document.querySelector<HTMLElement>(`[data-task-id="${id}"]`)?.scrollIntoView?.({ block: "center" }), 50);
    } else setForm({ token: request.token, commentId: request.commentId });
    onRequestHandled();
  }, [request, onRequestHandled]);

  const rows = [...open, ...(showDone ? done : [])];
  const current = rows.find((t) => t.id === currentId) ?? rows[0];

  const mark = (id: string, on: boolean) =>
    setSaving((s) => {
      const next = new Set(s);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });

  /** One write: the row shows "Saving…" until it settles; a refusal puts the banner up with a Retry. */
  const attempt = (what: string, id: string, start: (cb: { onError: (e: unknown) => void; onSettled: () => void }) => void) => {
    setFailure(null);
    mark(id, true);
    start({
      onError: (e) => setFailure({ text: `Could not ${what}. ${errorText(e)}`, retry: () => attempt(what, id, start) }),
      onSettled: () => mark(id, false),
    });
  };

  const toggle = (t: Task) => {
    if (isTemp(t)) return;
    const state = t.state === "open" ? "resolved" : "open";
    attempt(`${state === "resolved" ? "resolve" : "reopen"} “${t.body}”`, t.id, (cb) => update.mutate({ id: t.id, state }, cb));
  };
  const saveEdit = (t: Task, body: string) => {
    setEditingId(null);
    if (body === t.body) return;
    attempt(`edit “${t.body}”`, t.id, (cb) => update.mutate({ id: t.id, body }, cb));
  };
  const doDelete = (t: Task) => {
    setConfirmId(null);
    attempt(`delete “${t.body}”`, t.id, (cb) => remove.mutate(t.id, cb));
  };
  const submitNew = (body: string, commentId: string | undefined) => {
    setForm(null);
    attempt(`create the task “${body}”`, `new:${body}`, (cb) => create.mutate({ body, commentId }, cb));
  };
  const goTo = (commentId: string, threadId?: string) => {
    onTab("conversation");
    window.setTimeout(() => {
      const sel = threadId ? `[data-thread-id="${threadId}"]` : `[data-comment-id="${commentId}"]`;
      document.querySelector<HTMLElement>(sel)?.scrollIntoView?.({ block: "center" });
    }, 50);
  };

  useImperativeHandle(
    actionsRef,
    () => ({
      move: (delta) => {
        if (rows.length === 0) return;
        const i = current ? rows.indexOf(current) : -1;
        const next = rows[Math.max(0, Math.min(rows.length - 1, i + delta))];
        if (next) setCurrentId(next.id);
      },
      toggle: () => {
        if (current && !saving.has(current.id)) toggle(current);
      },
      edit: () => {
        if (current && current.state === "open" && !isTemp(current)) {
          setConfirmId(null);
          setForm(null);
          setEditingId(current.id);
        }
      },
    }),
  );

  const startNew = () => {
    setEditingId(null);
    setConfirmId(null);
    setForm({ token: Date.now() });
  };

  const linked = form?.commentId ? taskComment(detail, form.commentId) : undefined;
  const who = linked ? (linked.comment.isMine || linked.comment.author.login === detail.viewer ? "you" : linked.comment.author.login) : "";
  const context = linked ? [who, linked.where, quoteText(linked.comment)].filter(Boolean).join(" · ") : undefined;
  const [unlinked, setUnlinked] = useState<number | null>(null);
  const isLinked = !!form?.commentId && unlinked !== form.token;

  return (
    <div className="grid tasks" data-prr="review.grid">
      <div className="card" data-ui="card" data-surface="panel" data-prr="review.tasks">
        <div className="ch" data-ui="card-header" data-prr="review.tasks.header">
          <h2 data-prr="review.tasks.header.title">Tasks</h2>
          <span className={`chip ${open.length > 0 ? "warn" : "outline"}`} data-ui="chip" data-tone={open.length > 0 ? "warn" : "outline"} data-prr="review.tasks.header.open">{open.length} open</span>
          <span className="chip outline" data-ui="chip" data-tone="outline" data-prr="review.tasks.header.resolved">{done.length} resolved</span>
          <span className="spacer" data-prr="review.tasks.header.spacer" />
          <button type="button" className="btn sm" data-ui="button" data-size="sm" aria-expanded={form != null} onClick={startNew} data-prr="review.tasks.header.new">
            New task <span className="kbd" data-ui="keycap" data-prr="review.tasks.header.new.key">g t</span>
          </button>
        </div>
        <div className="tkscroll" data-ui="scroll" data-prr="review.tasks.body">
          {failure && (
            <div className="banner" role="alert" data-ui="banner" data-tone="bad" style={{ alignItems: "flex-start" }} data-prr="review.tasks.error">
              <span data-prr="review.tasks.error.text">{failure.text}</span>
              <span style={{ flex: 1 }} />
              <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={failure.retry} data-prr="review.tasks.error.retry">Retry</button>
            </div>
          )}
          <div data-prr="review.tasks.list">
            {form && (
              <TaskForm
                key={form.token}
                mode="create"
                kind={isLinked ? "comment" : "pr"}
                context={isLinked ? context : undefined}
                note={isLinked ? undefined : "Created on Bitbucket for everyone on this PR"}
                onSubmit={(body) => submitNew(body, isLinked ? form.commentId : undefined)}
                onCancel={() => setForm(null)}
                onUnlink={isLinked ? () => setUnlinked(form.token) : undefined}
              />
            )}
            {open.length === 0 && done.length === 0 && !form && (
              <div className="emp" data-ui="empty" data-prr="review.tasks.empty">
                <b data-prr="review.tasks.empty.title">No tasks on this PR</b>
                <span data-prr="review.tasks.empty.hint">Tasks are Bitbucket's to-do items. Add one here, or from a comment's Create task button.</span>
                <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={startNew} data-prr="review.tasks.empty.action">
                  New task <span className="kbd" data-ui="keycap" data-prr="review.tasks.empty.action.key">g t</span>
                </button>
              </div>
            )}
            {open.map(renderRow)}
          </div>
          {done.length > 0 && (
            <>
              <div className="rs" data-prr="review.tasks.resolved-toggle">
                <span data-prr="review.tasks.resolved-toggle.arrow">{showDone ? "▾" : "▸"}</span>
                <span data-text="secondary" data-prr="review.tasks.resolved-toggle.label">{done.length} resolved task{done.length === 1 ? "" : "s"}</span>
                <span className="spacer" data-prr="review.tasks.resolved-toggle.spacer" />
                <ActionLink prr="review.tasks.resolved-toggle.show" onClick={() => setShowDone(!showDone)}>{showDone ? "Hide" : "Show"}</ActionLink>
              </div>
              {showDone && (
                <div data-prr="review.tasks.resolved-list">
                  {done.map(renderRow)}
                </div>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );

  /** A plain function, not a component: the form inside must not remount on every render. */
  function renderRow(t: Task) {
    if (editingId === t.id) {
      return (
        <TaskForm
          key={t.id}
          mode="edit"
          kind={t.commentId ? "comment" : "pr"}
          initialBody={t.body}
          note="Only the text can change"
          onSubmit={(body) => saveEdit(t, body)}
          onCancel={() => setEditingId(null)}
        />
      );
    }
    return (
      <TaskRow
        key={t.id}
        task={t}
        detail={detail}
        now={now}
        current={current?.id === t.id}
        saving={saving.has(t.id)}
        confirming={confirmId === t.id}
        onCurrent={() => setCurrentId(t.id)}
        onToggle={() => toggle(t)}
        onEdit={() => {
          setForm(null);
          setEditingId(t.id);
        }}
        onAskDelete={() => setConfirmId(t.id)}
        onDelete={() => doDelete(t)}
        onCancelDelete={() => setConfirmId(null)}
        onGoTo={goTo}
      />
    );
  }
}
