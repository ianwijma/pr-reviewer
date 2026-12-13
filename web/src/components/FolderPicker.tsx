import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { fsApi } from "../api/checkout";
import "./folderPicker.css";

/** `/a/b` to `[{name:"/",path:"/"},{name:"a",path:"/a"},{name:"b",path:"/a/b"}]`. */
export function breadcrumbs(path: string): Array<{ name: string; path: string }> {
  const out = [{ name: "/", path: "/" }];
  let acc = "";
  for (const seg of path.split("/").filter(Boolean)) {
    acc += `/${seg}`;
    out.push({ name: seg, path: acc });
  }
  return out;
}

/**
 * Folder browser dialog (native modal, Escape closes). Mount it while open; it starts at
 * `initialPath` (or the home folder). Arrow keys move between folders, Enter opens one,
 * Backspace or ArrowLeft goes up. Reusable for any setting that holds a folder.
 */
export function FolderPicker(props: {
  initialPath?: string | null;
  title?: string;
  onChoose: (path: string) => void;
  onClose: () => void;
  prr: string;
}) {
  const { prr } = props;
  const ref = useRef<HTMLDialogElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [path, setPath] = useState<string | null>(props.initialPath?.startsWith("/") ? props.initialPath : null);
  const [hidden, setHidden] = useState(false);
  const dirs = useQuery({ queryKey: ["fs", "dirs", path, hidden], queryFn: () => fsApi.dirs(path, hidden), retry: false });
  useEffect(() => {
    const d = ref.current;
    if (d && !d.open) {
      if (typeof d.showModal === "function") d.showModal();
      else d.setAttribute("open", "");
    }
  }, []);
  const here = dirs.data?.path ?? path ?? "";
  const up = dirs.data?.parent ?? null;
  const rows = () => Array.from(list.current?.querySelectorAll<HTMLButtonElement>("button[data-row]") ?? []);
  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const items = rows();
    const i = items.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "ArrowDown") items[Math.min(items.length - 1, i + 1)]?.focus();
    else if (e.key === "ArrowUp") items[Math.max(0, i - 1)]?.focus();
    else if (e.key === "Home") items[0]?.focus();
    else if (e.key === "End") items[items.length - 1]?.focus();
    else if ((e.key === "Backspace" || e.key === "ArrowLeft") && up) setPath(up);
    else return;
    e.preventDefault();
  };
  const join = (name: string) => `${here === "/" ? "" : here}/${name}`;
  return (
    <dialog
      ref={ref}
      className="fp"
      data-ui="dialog"
      aria-label={props.title ?? "Choose a folder"}
      onClose={props.onClose}
      onClick={(e) => {
        if (e.target === ref.current) props.onClose();
      }}
      data-prr={prr}
    >
      <div className="fph" data-prr={`${prr}.header`}>
        <strong data-prr={`${prr}.title`}>{props.title ?? "Choose a folder"}</strong>
        <span className="spacer" style={{ flex: 1 }} data-prr={`${prr}.spacer`} />
        <button type="button" className="btn sm" data-ui="button" data-size="sm" disabled={!up} onClick={() => up && setPath(up)} data-prr={`${prr}.up`}>Up</button>
        <button type="button" className="btn sm" data-ui="button" data-size="sm" aria-pressed={hidden} onClick={() => setHidden(!hidden)} data-prr={`${prr}.hidden`}>
          {hidden ? "Hide hidden" : "Show hidden"}
        </button>
      </div>
      <nav className="fpcrumbs" aria-label="Folder path" data-prr={`${prr}.crumbs`}>
        {breadcrumbs(here).map((c, i, all) => (
          <span key={c.path} data-prr={`${prr}.crumb`}>
            <button type="button" aria-current={i === all.length - 1 ? "location" : undefined} onClick={() => setPath(c.path)} data-prr={`${prr}.crumb.link`}>{c.name}</button>
            {i > 0 && i < all.length - 1 ? "/" : ""}
          </span>
        ))}
      </nav>
      <div className="fplist" ref={list} onKeyDown={onKey} data-ui="scroll" data-prr={`${prr}.list`}>
        {dirs.isError && (
          <div role="alert" data-ui="notice" data-tone="bad" style={{ fontSize: 12, padding: "6px 10px" }} data-prr={`${prr}.error`}>
            {dirs.error instanceof Error ? dirs.error.message : "Could not read the folder."}
          </div>
        )}
        {dirs.isPending && <div data-text="secondary" style={{ padding: 8, fontSize: 12.5 }} data-prr={`${prr}.loading`}>Loading…</div>}
        {dirs.data?.dirs.map((d, i) => (
          <button
            key={d.name}
            type="button"
            className="fprow"
            data-row=""
            autoFocus={i === 0}
            onClick={() => setPath(join(d.name))}
            data-prr={`${prr}.row`}
          >
            <span aria-hidden="true" data-prr={`${prr}.row.icon`}>▸</span>
            <span className="mono" data-prr={`${prr}.row.name`}>{d.name}</span>
            {d.isGit && <span className="chip low" data-ui="chip" data-tone="low" data-prr={`${prr}.row.git`}>git</span>}
          </button>
        ))}
        {dirs.data && dirs.data.dirs.length === 0 && (
          <div data-text="secondary" style={{ padding: 8, fontSize: 12.5 }} data-prr={`${prr}.empty`}>No sub folders.</div>
        )}
      </div>
      <div className="fpfoot" data-prr={`${prr}.footer`}>
        <span className="mono" title={here} data-prr={`${prr}.current`}>{here}</span>
        <button type="button" className="btn sm" data-ui="button" data-size="sm" onClick={props.onClose} data-prr={`${prr}.cancel`}>Cancel</button>
        <button
          type="button"
          className="btn sm primary"
          data-ui="button"
          data-variant="primary"
          data-size="sm"
          disabled={!dirs.data}
          onClick={() => dirs.data && props.onChoose(dirs.data.path)}
          data-prr={`${prr}.choose`}
        >
          Choose this folder
        </button>
      </div>
    </dialog>
  );
}
