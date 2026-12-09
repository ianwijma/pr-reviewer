import { folderGroups, noiseNotice, splitPath, STATUS_CLASS, STATUS_LETTER, type PreparedFile } from "./model";

export interface FileTreeProps {
  /** Files to list (already noise- and text-filtered). */
  files: PreparedFile[];
  currentPath: string | undefined;
  threadCounts: Record<string, number>;
  /** Noise group: how many files it holds, whether it is hidden, and the total file count. */
  noiseCount: number;
  noiseHidden: boolean;
  totalFiles: number;
  filter: string;
  onFilter: (q: string) => void;
  onSelect: (path: string) => void;
  onToggleViewed: (path: string, viewed: boolean) => void;
  onToggleNoise: () => void;
  /** The forge has no viewed flag (caps.viewedFiles false): viewed is kept in prr only. */
  viewedLocal?: boolean;
}

export function FileTree(p: FileTreeProps) {
  const groups = folderGroups(p.files);
  return (
    <nav className="tree" aria-label="Files by folder" data-ui="scroll" data-surface="panel" data-prr="review.files">
      <div className="grp" data-prr="review.files.mode">
        <div className="seg" role="group" aria-label="Group files by" data-ui="segmented" data-prr="review.files.mode.switch">
          <span className="on" data-selected="" data-ui="segment" data-prr="review.files.mode.option">Folder</span>
          <span data-ui="segment" data-disabled="" aria-disabled="true" title="Comes in a later version" data-prr="review.files.mode.option">Concern</span>
        </div>
      </div>
      {groups.map((g) => (
        <div key={g.dir} data-prr="review.files.folder">
          <div className="grp" data-prr="review.files.group">
            <span className="mono truncate" title={g.dir || "(root)"} data-prr="review.files.group.title">{g.dir || "(root)"}</span>
            <span className="spacer" data-prr="review.files.group.spacer" />
            <span data-text="tertiary" style={{ fontSize: 11 }} data-prr="review.files.group.count">{g.files.length}</span>
          </div>
          {g.files.map((f) => {
            const file = f.file;
            const current = file.path === p.currentPath;
            const viewed = file.viewed === "viewed";
            const threads = p.threadCounts[file.path] ?? 0;
            return (
              <div
                key={file.path}
                className={`f${current ? " cur" : ""}`}
                role="button"
                tabIndex={0}
                aria-current={current ? "true" : undefined}
                title={file.oldPath ? `${file.oldPath} → ${file.path}` : file.path}
                data-current={current ? "" : undefined}
                data-viewed={viewed ? "" : undefined}
                data-noise={f.noise ? "" : undefined}
                data-path={file.path}
                onClick={() => p.onSelect(file.path)}
                onKeyDown={(e) => {
                  if (e.key === " " && e.target === e.currentTarget) {
                    e.preventDefault();
                    p.onSelect(file.path);
                  }
                }}
                data-prr="review.files.file"
              >
                <span
                  className="v"
                  role="checkbox"
                  aria-checked={viewed}
                  aria-label={`Viewed: ${file.path}`}
                  tabIndex={-1}
                  title={p.viewedLocal ? "Saved in prr only" : undefined}
                  onClick={(e) => {
                    e.stopPropagation();
                    p.onToggleViewed(file.path, !viewed);
                  }}
                  data-prr="review.files.file.viewed"
                >
                  {viewed ? "✓" : ""}
                </span>
                <span className={`st ${STATUS_CLASS[file.status]}`} data-status={file.status} data-prr="review.files.file.status">{STATUS_LETTER[file.status]}</span>
                <span className="nm" data-prr="review.files.file.name">{splitPath(file.path).base}</span>
                {file.viewed === "dismissed" && (
                  <span data-text="tertiary" style={{ fontSize: 11 }} title="changed since viewed" data-prr="review.files.file.note">changed</span>
                )}
                {threads > 0 && (
                  <span data-text="tertiary" style={{ fontSize: 11 }} title={`${threads} threads`} data-prr="review.files.file.comments">💬{threads}</span>
                )}
                <span className="add" data-ui="stat-add" data-prr="review.files.file.added">+{file.additions}</span>
                <span className="del" data-ui="stat-del" data-prr="review.files.file.removed">−{file.deletions}</span>
              </div>
            );
          })}
        </div>
      ))}
      {p.files.length === 0 && (
        <div className="noise" data-text="secondary" data-prr="review.files.empty">
          <span data-prr="review.files.empty.text">{p.filter ? "No file matches the filter" : "No files to show"}</span>
        </div>
      )}
      {p.noiseCount > 0 && (
        <div className="noise" data-prr="review.files.notice">
          <span className="kbd" data-ui="keycap" data-prr="review.files.notice.key">h</span>
          <span data-prr="review.files.notice.text">
            {p.noiseHidden ? noiseNotice(p.noiseCount, p.totalFiles) : `${p.noiseCount} generated and lock files shown (${p.totalFiles} files in total)`}
          </span>
          <span className="spacer" data-prr="review.files.notice.spacer" />
          <a
            href="#"
            role="button"
            onClick={(e) => {
              e.preventDefault();
              p.onToggleNoise();
            }}
            data-prr="review.files.notice.action"
          >
            {p.noiseHidden ? "Show" : "Hide"}
          </a>
        </div>
      )}
      <label className="noise" style={{ borderStyle: "solid" }} data-prr="review.files.filter">
        <span className="kbd" data-ui="keycap" data-prr="review.files.filter.key">t</span>
        <input
          type="text"
          className="flex-1 min-w-0 outline-none"
          style={{ border: 0, background: "transparent", color: "inherit", font: "inherit" }}
          placeholder="Type to filter files…"
          aria-label="Filter files"
          value={p.filter}
          onChange={(e) => p.onFilter(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              p.onFilter("");
              (e.target as HTMLInputElement).blur();
            }
          }}
          data-prr-focus="file-filter"
          data-prr="review.files.filter.input"
        />
      </label>
    </nav>
  );
}
