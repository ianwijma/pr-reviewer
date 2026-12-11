-- M6b watched people (decision 166): named groups of people per forge account, and their members.
-- Last-poll times and the Bitbucket members cache are not stored (in memory; a restart polls once).

CREATE TABLE watched_group (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id INTEGER NOT NULL REFERENCES account(id) ON DELETE CASCADE,
  name       TEXT NOT NULL,
  enabled    INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL,
  UNIQUE (account_id, name)
);

CREATE TABLE watched_author (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  group_id     INTEGER NOT NULL REFERENCES watched_group(id) ON DELETE CASCADE,
  user_id      TEXT NOT NULL,  -- BB: UUID with braces; GH: node id from user(login:)
  login        TEXT NOT NULL,  -- BB: account_id (path id fallback); GH: login used in author: search
  display_name TEXT,
  avatar_url   TEXT,
  created_at   TEXT NOT NULL,
  UNIQUE (group_id, user_id)
);

CREATE INDEX watched_author_user ON watched_author(user_id);
