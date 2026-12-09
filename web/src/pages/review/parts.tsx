import type { ReactNode } from "react";
import { useReviewWrite } from "./context";
import { initials } from "./model";

export function Avatar({ login, mine = false, bot = false, prr }: { login: string; mine?: boolean; bot?: boolean; prr: string }) {
  if (bot) {
    return <span className="avatar bot" data-ui="avatar" data-kind="bot" title={login} aria-label={`${login} (bot)`} data-prr={prr}>⚙</span>;
  }
  return (
    <span className="avatar" data-ui="avatar" data-author={mine ? "me" : undefined} title={login} data-prr={prr}>
      {mine ? "You" : initials(login)}
    </span>
  );
}

/** A button that needs a later milestone (rule 85): shown, disabled, no function. */
export function LaterButton({
  prr,
  children,
  keyHint,
  variant,
  small = true,
  title = "Comes in a later version",
}: {
  prr: string;
  children: ReactNode;
  keyHint?: string;
  variant?: "ok" | "danger" | "ghost" | "soft" | "primary" | "ai";
  small?: boolean;
  title?: string;
}) {
  const dataVariant = variant === "ok" ? "approve" : variant;
  return (
    <button
      type="button"
      disabled
      data-disabled=""
      title={title}
      className={`btn${small ? " sm" : ""}${variant ? ` ${variant}` : ""}`}
      data-ui="button"
      data-variant={dataVariant}
      data-size={small ? "sm" : undefined}
      data-prr={prr}
    >
      {children}
      {keyHint && (
        <>
          {" "}
          <span className="kbd" data-ui="keycap" data-prr={`${prr}.key`}>{keyHint}</span>
        </>
      )}
    </button>
  );
}

/** A header action button with a key hint. Same markup as LaterButton; `disabled` keeps the tooltip. */
export function ActionButton({
  prr,
  children,
  keyHint,
  variant,
  disabled = false,
  title,
  onClick,
}: {
  prr: string;
  children: ReactNode;
  keyHint?: string;
  variant?: "ok" | "danger" | "ghost" | "soft" | "primary";
  disabled?: boolean;
  title?: string;
  onClick: () => void;
}) {
  const dataVariant = variant === "ok" ? "approve" : variant;
  return (
    <button
      type="button"
      disabled={disabled}
      data-disabled={disabled ? "" : undefined}
      title={title}
      className={`btn${variant ? ` ${variant}` : ""}`}
      data-ui="button"
      data-variant={dataVariant}
      onClick={onClick}
      data-prr={prr}
    >
      {children}
      {keyHint && (
        <>
          {" "}
          <span className="kbd" data-ui="keycap" data-prr={`${prr}.key`}>{keyHint}</span>
        </>
      )}
    </button>
  );
}

/** A link that runs an action (the mockups use `<a href="#">`), so the theme's link style applies. */
export function ActionLink({ prr, onClick, children }: { prr: string; onClick: () => void; children: ReactNode }) {
  return (
    <a
      href="#"
      role="button"
      data-ui="link"
      onClick={(e) => {
        e.preventDefault();
        onClick();
      }}
      data-prr={prr}
    >
      {children}
    </a>
  );
}

/** "Create task" in a comment's actions (Bitbucket only): opens the new-task form on the Tasks tab, linked to the comment. */
export function CreateTaskButton({ commentId, prr }: { commentId: string; prr: string }) {
  const rw = useReviewWrite();
  if (!rw?.createTask) return null;
  const create = rw.createTask;
  return (
    <button type="button" className="btn sm ghost" data-ui="button" data-variant="ghost" data-size="sm" onClick={() => create(commentId)} data-prr={prr}>
      Create task <span className="kbd" data-ui="keycap" data-prr={`${prr}.key`}>g t</span>
    </button>
  );
}

export function Stat({ add, del, prr }: { add: number; del: number; prr: string }) {
  return (
    <>
      <span className="add" data-ui="stat-add" data-prr={`${prr}.added`}>+{add}</span>
      {" "}
      <span className="del" data-ui="stat-del" data-prr={`${prr}.removed`}>−{del}</span>
    </>
  );
}
