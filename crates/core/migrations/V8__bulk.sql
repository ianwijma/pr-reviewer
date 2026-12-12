-- M7 bulk and clusters (decisions 169, 170, 181; docs/specs/m7-bulk.md section 4.1).

-- One row per look-alike group. Personal state the forge lacks (plan 4.6, decision 169).
CREATE TABLE cluster (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,  -- ids live in URLs (/bulk/:id) and bulk_run; never reused
    signature      TEXT NOT NULL UNIQUE,   -- kind + grouping key; a recompute finds the same row again
    kind           TEXT NOT NULL,          -- bot_bump | author_batch | same_title | diff_shape, checked in Rust (as decision 109)
    title          TEXT NOT NULL,          -- e.g. "Bump lodash 4.17.x → 4.17.21"
    representative TEXT,                   -- pr_key I chose; NULL = automatic (decision 177)
    sample_size    INTEGER,                -- mine; NULL = not set yet, suggestion shown
    summary_run_id INTEGER REFERENCES ai_run(id) ON DELETE SET NULL,  -- latest AI pattern summary (section 8)
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);

-- Membership per cluster. Composite key allows one PR in many clusters (decision 174);
-- equivalence, pick and removal are per cluster because each has its own representative.
CREATE TABLE cluster_member (
    cluster_id  INTEGER NOT NULL REFERENCES cluster(id) ON DELETE CASCADE,
    pr_key      TEXT NOT NULL,
    head_sha    TEXT,                      -- member head the equivalence result is for
    rep_head    TEXT,                      -- representative head it was compared against
    equivalence TEXT CHECK (equivalence IN ('same', 'deviates')),  -- NULL = not checked
    reason      TEXT,                      -- deviation reason, one line
    sampled     INTEGER NOT NULL DEFAULT 0,
    removed     INTEGER NOT NULL DEFAULT 0, -- I removed it; a recompute must not re-add it
    PRIMARY KEY (cluster_id, pr_key)
);
CREATE INDEX cluster_member_pr ON cluster_member(pr_key);  -- inbox badges, all clusters of a PR

-- One row per bulk run, local or forge (decision 170). Shown as bulk-NNNN (id, zero-padded).
-- AUTOINCREMENT: an id is never reused, so an old action_log.bulk_id never points at a new run.
CREATE TABLE bulk_run (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    action      TEXT NOT NULL,             -- approve | request_changes | comment | done | snooze | tag, checked in Rust
    cluster_id  INTEGER REFERENCES cluster(id) ON DELETE SET NULL,
    cluster_title TEXT,                    -- snapshot, the cluster may be gone later
    body        TEXT,                      -- shared comment as typed, before the disclosure footer
    params      TEXT,                      -- JSON for local actions (snooze until, tags added/removed)
    state       TEXT NOT NULL CHECK (state IN ('running', 'finished', 'interrupted')),
    created_at  TEXT NOT NULL,
    finished_at TEXT
);
CREATE INDEX bulk_run_created ON bulk_run(created_at);

-- One row per target or left-out PR of a run: what was targeted and what was held back.
CREATE TABLE bulk_item (
    run_id     INTEGER NOT NULL REFERENCES bulk_run(id) ON DELETE CASCADE,
    pr_key     TEXT NOT NULL,
    position   INTEGER NOT NULL,           -- order shown and processed
    head_sha   TEXT,                       -- head checked at preview; writes target it
    left_out   TEXT,                       -- ExcludeReason code; NULL = a target. Item state is derived from its steps
    updated_at TEXT NOT NULL,
    PRIMARY KEY (run_id, pr_key)
);

-- One row per forge call of a target. Own table, not submit_step: the bulk path never
-- reads or deletes submit_step, draft_review or draft_comment (my per-PR review stays untouched).
CREATE TABLE bulk_step (
    run_id     INTEGER NOT NULL,
    pr_key     TEXT NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('review', 'verdict', 'comment', 'note')),
    state      TEXT NOT NULL DEFAULT 'pending'
               CHECK (state IN ('pending', 'posting', 'posted', 'failed', 'unknown')),
    remote_id  TEXT,                       -- review / comment id once posted or confirmed
    error      TEXT,                       -- redacted one line
    started_at TEXT,                       -- set when it goes to posting; lower bound for the confirm read
    updated_at TEXT NOT NULL,
    PRIMARY KEY (run_id, pr_key, kind),
    FOREIGN KEY (run_id, pr_key) REFERENCES bulk_item(run_id, pr_key) ON DELETE CASCADE
);
CREATE INDEX bulk_step_state ON bulk_step(state);
