CREATE TABLE account (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    forge        TEXT NOT NULL,
    host         TEXT NOT NULL,
    login        TEXT NOT NULL,
    user_id      TEXT NOT NULL,
    token_kind   TEXT NOT NULL,
    keychain_ref TEXT NOT NULL,
    created_at   TEXT NOT NULL
);

CREATE TABLE watched_repo (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id    INTEGER NOT NULL REFERENCES account(id) ON DELETE CASCADE,
    owner         TEXT NOT NULL,
    repo          TEXT NOT NULL,
    enabled       INTEGER NOT NULL DEFAULT 1,
    sync_cursor   TEXT,
    last_activity TEXT,
    UNIQUE (account_id, owner, repo)
);

CREATE TABLE pr_cache (
    pr_key        TEXT PRIMARY KEY,
    account_id    INTEGER NOT NULL REFERENCES account(id) ON DELETE CASCADE,
    head_sha      TEXT NOT NULL,
    summary_json  TEXT NOT NULL,
    sections_json TEXT NOT NULL,
    fetched_at    TEXT NOT NULL
);
CREATE INDEX pr_cache_account ON pr_cache(account_id);

CREATE TABLE pr_local (
    pr_key                  TEXT PRIMARY KEY,
    done_until_sha          TEXT,
    snoozed_until           TEXT,
    snooze_until_update_at  TEXT,
    last_reviewed_head_sha  TEXT,
    last_opened_at          TEXT
);

CREATE TABLE setting (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
