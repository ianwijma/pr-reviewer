-- M9 metrics (spec section 4.1, decision 192). Local only (decision 21).
-- Event kinds `comment`, `verdict` and `merge` join `open`, `focus` and `fileView`;
-- `detail` holds the verdict (approve | request_changes | comment).

ALTER TABLE metric_event ADD COLUMN detail TEXT;
CREATE INDEX metric_event_kind_at ON metric_event(kind, at);

-- One row per PR the metrics know. `repo` is host/owner/repo as inside pr_key.
CREATE TABLE metric_pr (
    pr_key             TEXT PRIMARY KEY,
    forge              TEXT NOT NULL,
    repo               TEXT NOT NULL,
    number             INTEGER NOT NULL,
    title              TEXT NOT NULL,
    url                TEXT,
    files_total        INTEGER,
    lines_changed      INTEGER,            -- additions + deletions, last known
    first_seen_at      TEXT,               -- first time sync put it in the inbox
    approved_at        TEXT,               -- my last approve
    merged_at          TEXT,
    closed_at          TEXT,               -- closed without merge (the prune needs it)
    merge_checked_at   TEXT,
    followup_checked_at TEXT
);
CREATE INDEX metric_pr_repo ON metric_pr(repo);
CREATE INDEX metric_pr_merged_at ON metric_pr(merged_at);

CREATE TABLE metric_followup (
    id               INTEGER PRIMARY KEY,
    pr_key           TEXT NOT NULL REFERENCES metric_pr(pr_key) ON DELETE CASCADE,
    kind             TEXT NOT NULL CHECK (kind IN ('revert', 'fixup')),
    other_pr_key     TEXT NOT NULL,
    other_title      TEXT NOT NULL,
    other_url        TEXT,
    other_created_at TEXT NOT NULL,
    found_at         TEXT NOT NULL,
    UNIQUE (pr_key, other_pr_key)
);
CREATE INDEX metric_followup_pr ON metric_followup(pr_key);

-- Backfill from the audit log (ok rows only).
INSERT INTO metric_event (pr_key, kind, detail, at)
SELECT pr_key,
       CASE WHEN action LIKE 'review.%' THEN 'verdict'
            WHEN action LIKE 'comment.%' THEN 'comment'
            ELSE 'merge' END,
       CASE action WHEN 'review.approve' THEN 'approve'
                   WHEN 'review.request_changes' THEN 'request_changes'
                   WHEN 'review.comment' THEN 'comment' END,
       at
FROM action_log
WHERE result = 'ok' AND pr_key IS NOT NULL
  AND action IN ('review.approve', 'review.request_changes', 'review.comment',
                 'comment.line', 'comment.file', 'comment.pr', 'comment.reply', 'pr.merge');

INSERT INTO metric_pr (pr_key, forge, repo, number, title, approved_at, merged_at)
SELECT a.pr_key, a.forge,
       substr(a.pr_key, instr(a.pr_key, ':') + 1,
              length(a.pr_key) - instr(a.pr_key, ':') - length('#' || a.number)),
       a.number, '', MAX(a.at),
       (SELECT MAX(m.at) FROM action_log m
         WHERE m.pr_key = a.pr_key AND m.action = 'pr.merge' AND m.result = 'ok')
FROM action_log a
WHERE a.result = 'ok' AND a.action = 'review.approve'
  AND a.pr_key IS NOT NULL AND a.number IS NOT NULL
GROUP BY a.pr_key;
