import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { isHeadChanged } from "../../api/client";
import { displayKeys } from "../../keys/registry";
import { disclosureText, hasSuggestion, withSuggestion, withoutSuggestion } from "./compose";
import { useRegisterComposer } from "./context";

export interface ComposerProps {
  /** Hook prefix; `review.composer` unless the box sits in another region. */
  prr?: string;
  /** Short line above the box ("Comment on src/app.ts:12"). */
  title?: string;
  initialBody?: string;
  placeholder?: string;
  /** Footer text the server appends, shown read-only. */
  disclosureNote: string;
  /**
   * Line and file comments can be batched. When set, "Add to drafts" is the primary action and
   * "Post now" the second one; otherwise the post button is the primary one.
   */
  onDraft?: (body: string) => Promise<unknown>;
  onPost?: (body: string) => Promise<unknown>;
  postLabel?: string;
  /** The new-side text of the selection: shows the suggestion toggle and prefills the block. */
  suggestionSeed?: string;
  /** The forge has no suggestion blocks (`caps.suggestions` false): the block is posted as a labelled code block and cannot be applied. */
  suggestAsCode?: boolean;
  /** Start with the suggestion block already in. */
  startWithSuggestion?: boolean;
  onCancel: () => void;
  /** Refetch the PR. When set, a "the PR changed" refusal offers a Reload button (the text is kept). */
  onReload?: () => void;
  autoFocus?: boolean;
  /** Marks the textarea so a key can focus it (`data-prr-focus`). */
  focusId?: string;
  /** Hide the disclosure line (the box is an edit of a body that already has none to add). */
  hideDisclosure?: boolean;
  /**
   * Keeps the unsent text while the box is open, so a re-render of the diff that rebuilds this box
   * does not lose what was typed. Cleared on send and on cancel.
   */
  stashKey?: string;
}

const stash = new Map<string, string>();

const errorText = (e: unknown) => (e instanceof Error ? e.message : "Unknown error");

/**
 * The comment box (spec 6). Mod+Enter runs the primary action, Esc cancels. Errors stay in the box,
 * with the text kept, so the reviewer can retry. Nothing is sent until a button or Mod+Enter.
 */
export function Composer({
  prr = "review.composer",
  title,
  initialBody = "",
  placeholder = "Leave a comment (Markdown)",
  disclosureNote,
  onDraft,
  onPost,
  postLabel = "Post now",
  suggestionSeed,
  suggestAsCode,
  startWithSuggestion,
  onCancel,
  onReload,
  autoFocus = true,
  focusId,
  hideDisclosure,
  stashKey,
}: ComposerProps) {
  const [body, setBodyState] = useState(() => {
    const kept = stashKey ? stash.get(stashKey) : undefined;
    if (kept !== undefined) return kept;
    return startWithSuggestion && suggestionSeed !== undefined && !hasSuggestion(initialBody) ? withSuggestion(initialBody, suggestionSeed) : initialBody;
  });
  const setBody = (v: string) => {
    if (stashKey) stash.set(stashKey, v);
    setBodyState(v);
  };
  useRegisterComposer();
  const [busy, setBusy] = useState<"draft" | "post" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [headChanged, setHeadChanged] = useState(false);
  const ref = useRef<HTMLTextAreaElement>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  useEffect(() => {
    if (!autoFocus) return;
    const el = ref.current;
    if (!el) return;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  }, [autoFocus]);

  const empty = body.trim() === "";
  const run = async (kind: "draft" | "post") => {
    const fn = kind === "draft" ? onDraft : onPost;
    if (!fn || empty || busy) return;
    setBusy(kind);
    setError(null);
    setHeadChanged(false);
    try {
      await fn(body);
      if (stashKey) stash.delete(stashKey);
    } catch (e) {
      if (alive.current) {
        setError(errorText(e));
        setHeadChanged(isHeadChanged(e));
      }
    } finally {
      if (alive.current) setBusy(null);
    }
  };
  const primary: "draft" | "post" = onDraft ? "draft" : "post";

  const cancel = () => {
    if (stashKey) stash.delete(stashKey);
    onCancel();
  };
  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      cancel();
    } else if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      e.stopPropagation();
      void run(primary);
    }
  };

  const suggestOn = hasSuggestion(body);
  const toggleSuggest = () => {
    setBody(suggestOn ? withoutSuggestion(body) : withSuggestion(body, suggestionSeed ?? ""));
    ref.current?.focus();
  };

  return (
    <div className="inl composer" data-ui="inline-comment" data-state="composing" data-prr={prr}>
      {title && (
        <div className="h" data-prr={`${prr}.title`}>
          <b data-prr={`${prr}.title.text`}>{title}</b>
        </div>
      )}
      <div className="b" data-prr={`${prr}.body`}>
        <div className="inp" data-ui="field" data-prr={`${prr}.input`}>
          <textarea
            ref={ref}
            value={body}
            rows={3}
            placeholder={placeholder}
            aria-label={title ?? "Comment"}
            disabled={busy !== null}
            onChange={(e) => setBody(e.target.value)}
            onKeyDown={onKeyDown}
            data-prr-focus={focusId}
            data-prr={`${prr}.input.field`}
          />
        </div>
        {!hideDisclosure && (
          <div className="disclosure" data-text="secondary" data-prr={`${prr}.disclosure`}>
            Ends with: {disclosureText(disclosureNote)}
          </div>
        )}
        {error && (
          <div className="mt-1 p-2" role="alert" style={{ fontSize: 12 }} data-ui="notice" data-tone="bad" data-prr={`${prr}.error`}>
            <b data-prr={`${prr}.error.title`}>Could not post.</b> <span data-prr={`${prr}.error.message`}>{error}</span>
            {headChanged && onReload && (
              <>
                {" "}
                <button
                  type="button"
                  className="btn sm"
                  data-ui="button"
                  data-size="sm"
                  onClick={() => {
                    onReload();
                    setError(null);
                    setHeadChanged(false);
                  }}
                  data-prr={`${prr}.error.reload`}
                >
                  Reload
                </button>
              </>
            )}
          </div>
        )}
      </div>
      <div className="f" data-ui="inline-comment-footer" data-prr={`${prr}.footer`}>
        {onDraft && (
          <button
            type="button"
            className="btn sm primary"
            data-ui="button"
            data-variant="primary"
            data-size="sm"
            disabled={empty || busy !== null}
            onClick={() => void run("draft")}
            data-prr={`${prr}.action.draft`}
          >
            {busy === "draft" ? "Adding…" : "Add to drafts"} <span className="kbd" data-ui="keycap" data-prr={`${prr}.action.draft.key`}>{displayKeys("$mod+Enter")}</span>
          </button>
        )}
        {onPost && (
          <button
            type="button"
            className={`btn sm${onDraft ? "" : " primary"}`}
            data-ui="button"
            data-variant={onDraft ? undefined : "primary"}
            data-size="sm"
            disabled={empty || busy !== null}
            onClick={() => void run("post")}
            data-prr={`${prr}.action.post`}
          >
            {busy === "post" ? "Posting…" : postLabel}
            {!onDraft && (
              <>
                {" "}
                <span className="kbd" data-ui="keycap" data-prr={`${prr}.action.post.key`}>{displayKeys("$mod+Enter")}</span>
              </>
            )}
          </button>
        )}
        <button type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" disabled={busy !== null} onClick={cancel} data-prr={`${prr}.action.cancel`}>
          Cancel <span className="kbd" data-ui="keycap" data-prr={`${prr}.action.cancel.key`}>Esc</span>
        </button>
        <span className="spacer flex-1" data-prr={`${prr}.footer.spacer`} />
        {suggestionSeed !== undefined && (
          <button
            type="button"
            className="btn sm soft"
            data-ui="button"
            data-variant="soft"
            data-size="sm"
            aria-pressed={suggestOn}
            data-selected={suggestOn ? "" : undefined}
            title={suggestAsCode ? "Adds a code block labelled Suggested change. It cannot be applied from here." : "Suggest a change to the selected lines"}
            onClick={toggleSuggest}
            data-prr={`${prr}.suggest`}
          >
            Suggest change <span className="kbd" data-ui="keycap" data-prr={`${prr}.suggest.key`}>s</span>
          </button>
        )}
      </div>
    </div>
  );
}
