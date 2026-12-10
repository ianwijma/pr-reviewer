-- M5 AI review (spec section 13, decision 109). Engine, kind and error kind values
-- are checked in Rust, not SQL. Times are RFC 3339 text like the rest of crates/core.

CREATE TABLE chat_session (
    id                INTEGER PRIMARY KEY,
    pr_key            TEXT NOT NULL,
    engine            TEXT NOT NULL,            -- checked in Rust
    model             TEXT,
    engine_session_id TEXT,                     -- set after the first turn
    head_sha          TEXT NOT NULL,            -- head the context dir was built from
    context_dir       TEXT,                     -- kept while the session lives (decision 122)
    last_total_cost_usd REAL,                   -- Claude reports a running total; subtract for per-turn cost
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);
CREATE INDEX chat_session_pr ON chat_session(pr_key, updated_at);

CREATE TABLE ai_run (
    id             INTEGER PRIMARY KEY,
    pr_key         TEXT NOT NULL,
    head_sha       TEXT NOT NULL,
    engine         TEXT NOT NULL,               -- checked in Rust
    model          TEXT,                        -- NULL = CLI default
    kind           TEXT NOT NULL,               -- checked in Rust
    mode           TEXT NOT NULL DEFAULT 'api' CHECK (mode IN ('api', 'checkout')),
    priority       INTEGER NOT NULL,            -- 0 chat, 1 open PR, 2 preview/next, 3 list
    state          TEXT NOT NULL CHECK (state IN ('queued', 'running', 'done', 'failed', 'cancelled')),
    chat_session_id INTEGER REFERENCES chat_session(id) ON DELETE SET NULL,  -- deleting a chat keeps runs
    retry_of       INTEGER REFERENCES ai_run(id) ON DELETE SET NULL,
    handed_over_from TEXT,                      -- engine id when moved by hand-over
    queued_at      TEXT NOT NULL,
    started_at     TEXT,
    finished_at    TEXT,
    input_tokens   INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER,
    cost_usd       REAL,                        -- CLI estimate, Claude only
    session_id     TEXT,                        -- engine session / thread id
    summary        TEXT,                        -- review summary (decision 112)
    error_kind     TEXT,                        -- checked in Rust
    error          TEXT,                        -- redacted one line
    context_files  TEXT                         -- JSON array [{path, bytes, side, masked}], display only, never queried
);
CREATE INDEX ai_run_pr ON ai_run(pr_key, head_sha, kind, state);
CREATE INDEX ai_run_state ON ai_run(state, priority, queued_at);
CREATE INDEX ai_run_queued_at ON ai_run(queued_at);
CREATE UNIQUE INDEX ai_run_one_active_review ON ai_run(pr_key, head_sha)
    WHERE kind = 'review' AND state IN ('queued', 'running');

CREATE TABLE ai_finding (
    id             INTEGER PRIMARY KEY,
    run_id         INTEGER NOT NULL REFERENCES ai_run(id),  -- no cascade: prune keeps findings
    pr_key         TEXT NOT NULL,               -- copy of run.pr_key for the per-PR query
    path           TEXT NOT NULL,
    side           TEXT NOT NULL CHECK (side IN ('LEFT', 'RIGHT')),
    anchor         TEXT NOT NULL DEFAULT 'line' CHECK (anchor IN ('line', 'file')),
    start_line     INTEGER,
    end_line       INTEGER,
    severity       TEXT NOT NULL CHECK (severity IN ('high', 'medium', 'low')),
    category       TEXT NOT NULL,               -- checked in Rust (decision 116)
    title          TEXT NOT NULL,
    body           TEXT NOT NULL,
    evidence       TEXT NOT NULL,
    confidence     REAL NOT NULL CHECK (confidence BETWEEN 0 AND 1),
    in_diff        INTEGER NOT NULL DEFAULT 1,  -- 0 = kept as related out-of-diff finding (decision 117)
    verified       TEXT CHECK (verified IN ('valid', 'invalid', 'unsure')),  -- NULL until M6
    status         TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'accepted', 'dismissed')),
    dismiss_reason TEXT,                        -- checked in Rust (decision 115)
    dismiss_note   TEXT,
    draft_id       INTEGER REFERENCES draft_comment(id) ON DELETE SET NULL,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    CHECK ((anchor = 'file' AND start_line IS NULL AND end_line IS NULL)
        OR (anchor = 'line' AND start_line IS NOT NULL AND end_line IS NOT NULL))
);
CREATE INDEX ai_finding_pr ON ai_finding(pr_key, status);
CREATE INDEX ai_finding_run ON ai_finding(run_id);
CREATE INDEX ai_finding_draft ON ai_finding(draft_id);

-- A deleted draft sets its finding back to open (decision 109). The timestamp is
-- whole-second RFC 3339 UTC, which is what jiff writes and parses elsewhere.
-- BEFORE DELETE: the ON DELETE SET NULL action of ai_finding.draft_id runs before an
-- AFTER trigger and would clear draft_id, so the trigger would match nothing.
CREATE TRIGGER ai_finding_draft_deleted BEFORE DELETE ON draft_comment
BEGIN
    UPDATE ai_finding SET status = 'open', draft_id = NULL, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
    WHERE draft_id = OLD.id AND status = 'accepted';
END;

CREATE TABLE chat_message (
    id          INTEGER PRIMARY KEY,
    session_id  INTEGER NOT NULL REFERENCES chat_session(id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    content     TEXT NOT NULL,
    sel_path    TEXT, sel_side TEXT CHECK (sel_side IN ('LEFT', 'RIGHT')), sel_start INTEGER, sel_end INTEGER,
    finding_id  INTEGER REFERENCES ai_finding(id) ON DELETE SET NULL,
    run_id      INTEGER REFERENCES ai_run(id) ON DELETE SET NULL,
    tools       TEXT,                           -- JSON array of tool lines shown in grey, display only
    created_at  TEXT NOT NULL
);
CREATE INDEX chat_message_session ON chat_message(session_id, id);
