-- M4: local viewed (Bitbucket has no native viewed), local tags (both forges),
-- sequenced submit steps (Bitbucket posts one call at a time).

CREATE TABLE file_viewed (
    pr_key           TEXT NOT NULL,
    path             TEXT NOT NULL,
    head_sha_at_view TEXT NOT NULL,
    viewed_at        TEXT NOT NULL,
    PRIMARY KEY (pr_key, path)
);

CREATE TABLE pr_tag (
    pr_key     TEXT NOT NULL,
    tag        TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (pr_key, tag)
);
CREATE INDEX pr_tag_tag ON pr_tag(tag COLLATE NOCASE);

CREATE TABLE submit_step (
    pr_key    TEXT NOT NULL,
    run_id    TEXT NOT NULL,
    kind      TEXT NOT NULL CHECK (kind IN ('summary', 'verdict', 'note')),
    state     TEXT NOT NULL DEFAULT 'pending'
              CHECK (state IN ('pending', 'posting', 'posted', 'failed')),
    remote_id TEXT,
    error     TEXT,
    PRIMARY KEY (pr_key, run_id, kind)
);
