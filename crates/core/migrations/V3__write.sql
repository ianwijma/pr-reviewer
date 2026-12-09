CREATE TABLE draft_comment (
    id         INTEGER PRIMARY KEY,
    pr_key     TEXT NOT NULL,
    subject    TEXT NOT NULL CHECK (subject IN ('line', 'file')),
    path       TEXT NOT NULL,
    side       TEXT CHECK (side IN ('LEFT', 'RIGHT')),
    line       INTEGER,
    start_line INTEGER,
    start_side TEXT CHECK (start_side IN ('LEFT', 'RIGHT')),
    body       TEXT NOT NULL,
    origin     TEXT NOT NULL DEFAULT 'human' CHECK (origin IN ('human', 'ai')),
    finding_id TEXT,
    head_sha   TEXT NOT NULL,
    state      TEXT NOT NULL DEFAULT 'draft'
               CHECK (state IN ('draft', 'posting', 'posted', 'failed')),
    error      TEXT,
    remote_id  TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX draft_comment_pr ON draft_comment(pr_key);

CREATE TABLE draft_review (
    pr_key     TEXT PRIMARY KEY,
    verdict    TEXT,
    summary    TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

CREATE TABLE action_log (
    id      INTEGER PRIMARY KEY,
    at      TEXT NOT NULL,
    forge   TEXT NOT NULL,
    pr_key  TEXT,
    repo    TEXT,
    number  INTEGER,
    action  TEXT NOT NULL,
    summary TEXT NOT NULL,
    bulk_id TEXT,
    result  TEXT NOT NULL CHECK (result IN ('ok', 'failed')),
    detail  TEXT,
    url     TEXT
);
CREATE INDEX action_log_at ON action_log(at);
