CREATE TABLE metric_event (
    id         INTEGER PRIMARY KEY,
    pr_key     TEXT NOT NULL,
    kind       TEXT NOT NULL,
    visible_ms INTEGER,
    path       TEXT,
    at         TEXT NOT NULL
);
CREATE INDEX metric_event_pr_at ON metric_event(pr_key, at);
