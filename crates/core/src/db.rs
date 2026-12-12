//! SQLite storage: one writer and one reader connection (WAL), migrations
//! at open, small typed repository functions (spec section 5.2).
//!
//! Times are `jiff::Timestamp`, stored as RFC 3339 text.

use std::path::Path;

use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};
use rusqlite_migration::{M, Migrations};

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("database connection: {0}")]
    Conn(#[from] tokio_rusqlite::Error),
    #[error("migration: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    #[error(
        "this database was written by a newer prr (schema {found}, this prr knows {supported}); \
         update prr to open it. prr does not downgrade a database, so nothing was changed"
    )]
    NewerVersion { found: i64, supported: i64 },
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

pub type DbResult<T> = Result<T, DbError>;

/// Refuse a database written by a newer prr: there is no downgrade migration, and opening it
/// could corrupt data this version does not know. Runs before anything touches the file.
fn refuse_newer(c: &Connection) -> Result<(), DbError> {
    let found: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let supported = i64::try_from(migration_list().len()).unwrap_or(i64::MAX);
    if found > supported {
        return Err(DbError::NewerVersion { found, supported });
    }
    Ok(())
}

fn migrations() -> Migrations<'static> {
    Migrations::new(migration_list())
}

fn migration_list() -> Vec<M<'static>> {
    vec![
        M::up(include_str!("../migrations/V1__init.sql")),
        M::up(include_str!("../migrations/V2__review.sql")),
        M::up(include_str!("../migrations/V3__write.sql")),
        M::up(include_str!("../migrations/V4__bitbucket.sql")),
        M::up(include_str!("../migrations/V5__ai.sql")),
        M::up(include_str!("../migrations/V6__verify_note.sql")),
        M::up(include_str!("../migrations/V7__watched_people.sql")),
        M::up(include_str!("../migrations/V8__bulk.sql")),
        M::up(include_str!("../migrations/V9__checkout.sql")),
        M::up(include_str!("../migrations/V10__metrics.sql")),
    ]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAccount {
    pub forge: String,
    pub host: String,
    pub login: String,
    pub user_id: String,
    pub token_kind: String,
    pub keychain_ref: String,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: i64,
    pub forge: String,
    pub host: String,
    pub login: String,
    pub user_id: String,
    pub token_kind: String,
    pub keychain_ref: String,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWatchedRepo {
    pub owner: String,
    pub repo: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedRepo {
    pub id: i64,
    pub account_id: i64,
    pub owner: String,
    pub repo: String,
    pub enabled: bool,
    pub sync_cursor: Option<String>,
    pub last_activity: Option<Timestamp>,
    /// Local clone used by checkout mode.
    pub checkout_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrCacheRow {
    pub pr_key: String,
    pub account_id: i64,
    pub head_sha: String,
    pub summary_json: String,
    pub sections_json: String,
    pub fetched_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PrLocal {
    pub pr_key: String,
    pub done_until_sha: Option<String>,
    pub snoozed_until: Option<Timestamp>,
    pub snooze_until_update_at: Option<Timestamp>,
    pub last_reviewed_head_sha: Option<String>,
    pub last_opened_at: Option<Timestamp>,
}

/// A metric event to store. `kind` is the wire name (`open`, `focus`, `fileView`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMetricEvent {
    pub pr_key: String,
    pub kind: String,
    pub visible_ms: Option<i64>,
    pub path: Option<String>,
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMetricEvent {
    pub pr_key: String,
    pub kind: String,
    pub visible_ms: Option<i64>,
    pub path: Option<String>,
    pub at: Timestamp,
}

pub(crate) fn ts_text(ts: &Timestamp) -> String {
    ts.to_string()
}

pub(crate) fn ts_col(row: &Row<'_>, idx: usize) -> rusqlite::Result<Timestamp> {
    let s: String = row.get(idx)?;
    s.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub(crate) fn ts_col_opt(row: &Row<'_>, idx: usize) -> rusqlite::Result<Option<Timestamp>> {
    let s: Option<String> = row.get(idx)?;
    s.map(|s| {
        s.parse().map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(idx, rusqlite::types::Type::Text, Box::new(e))
        })
    })
    .transpose()
}

fn account_row(r: &Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        id: r.get(0)?,
        forge: r.get(1)?,
        host: r.get(2)?,
        login: r.get(3)?,
        user_id: r.get(4)?,
        token_kind: r.get(5)?,
        keychain_ref: r.get(6)?,
        created_at: ts_col(r, 7)?,
    })
}

fn watched_row(r: &Row<'_>) -> rusqlite::Result<WatchedRepo> {
    Ok(WatchedRepo {
        id: r.get(0)?,
        account_id: r.get(1)?,
        owner: r.get(2)?,
        repo: r.get(3)?,
        enabled: r.get(4)?,
        sync_cursor: r.get(5)?,
        last_activity: ts_col_opt(r, 6)?,
        checkout_path: r.get(7)?,
    })
}

fn cache_row(r: &Row<'_>) -> rusqlite::Result<PrCacheRow> {
    Ok(PrCacheRow {
        pr_key: r.get(0)?,
        account_id: r.get(1)?,
        head_sha: r.get(2)?,
        summary_json: r.get(3)?,
        sections_json: r.get(4)?,
        fetched_at: ts_col(r, 5)?,
    })
}

fn local_row(r: &Row<'_>) -> rusqlite::Result<PrLocal> {
    Ok(PrLocal {
        pr_key: r.get(0)?,
        done_until_sha: r.get(1)?,
        snoozed_until: ts_col_opt(r, 2)?,
        snooze_until_update_at: ts_col_opt(r, 3)?,
        last_reviewed_head_sha: r.get(4)?,
        last_opened_at: ts_col_opt(r, 5)?,
    })
}

const LOCAL_COLS: &str = "pr_key, done_until_sha, snoozed_until, snooze_until_update_at, \
                          last_reviewed_head_sha, last_opened_at";

/// Handle to the database. Cheap to clone.
#[derive(Clone)]
pub struct Db {
    writer: tokio_rusqlite::Connection,
    reader: tokio_rusqlite::Connection,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Db")
    }
}

impl Db {
    /// Open (creating with mode 0600) the database file, set WAL, run migrations.
    pub async fn open(path: impl AsRef<Path>) -> DbResult<Self> {
        let path = path.as_ref();
        create_private_file(path)?;
        let writer = tokio_rusqlite::Connection::open(path).await?;
        writer
            .call(|c| {
                refuse_newer(c)?;
                c.pragma_update(None, "journal_mode", "WAL")?;
                connection_pragmas(c)?;
                Ok::<_, DbError>(migrations().to_latest(c)?)
            })
            .await
            .map_err(flatten)?;
        let reader = tokio_rusqlite::Connection::open(path).await?;
        reader
            .call(|c| {
                connection_pragmas(c)?;
                c.pragma_update(None, "query_only", "ON")
            })
            .await?;
        Ok(Self { writer, reader })
    }

    /// In-memory database for tests. Reads and writes share one connection.
    pub async fn open_in_memory() -> DbResult<Self> {
        let writer = tokio_rusqlite::Connection::open_in_memory().await?;
        writer
            .call(|c| {
                connection_pragmas(c)?;
                Ok::<_, DbError>(migrations().to_latest(c)?)
            })
            .await
            .map_err(flatten)?;
        Ok(Self {
            reader: writer.clone(),
            writer,
        })
    }

    pub(crate) async fn write<R, F>(&self, f: F) -> DbResult<R>
    where
        F: FnOnce(&mut Connection) -> rusqlite::Result<R> + Send + 'static,
        R: Send + 'static,
    {
        Ok(self.writer.call(f).await?)
    }

    pub(crate) async fn read<R, F>(&self, f: F) -> DbResult<R>
    where
        F: FnOnce(&mut Connection) -> rusqlite::Result<R> + Send + 'static,
        R: Send + 'static,
    {
        Ok(self.reader.call(f).await?)
    }

    /// Write a consistent copy of the whole database (WAL content included) to `dest` with
    /// `VACUUM INTO` (decision 198). `dest` is replaced if it exists and is created with mode 0600
    /// before SQLite writes to it.
    pub async fn backup_to(&self, dest: impl AsRef<Path>) -> DbResult<()> {
        let dest = dest.as_ref().to_path_buf();
        match std::fs::remove_file(&dest) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        // VACUUM INTO accepts an empty file: make it private first, so the copy is never readable by others.
        create_private_file(&dest)?;
        let target = dest.to_string_lossy().into_owned();
        let res = self
            .write(move |c| c.execute("VACUUM INTO ?1", [target]).map(|_| ()))
            .await;
        if res.is_err() {
            let _ = std::fs::remove_file(&dest);
        }
        res
    }

    /// Close both connections now and wait for it: SQLite folds the WAL into the file and removes the
    /// `-wal` and `-shm` files when the last connection closes. Dropping the handles only asks the
    /// connection threads to close, and a process that exits right after can beat them. Every clone of
    /// this handle fails afterwards, so call it only when the process is about to end.
    pub async fn close(&self) -> DbResult<()> {
        self.writer.clone().close().await?;
        self.reader.clone().close().await?;
        Ok(())
    }

    /// Applied migration version (`PRAGMA user_version`).
    pub async fn schema_version(&self) -> DbResult<i64> {
        self.read(|c| c.query_row("PRAGMA user_version", [], |r| r.get(0)))
            .await
    }

    // accounts

    pub async fn insert_account(&self, a: NewAccount) -> DbResult<i64> {
        self.write(move |c| {
            c.execute(
                "INSERT INTO account (forge, host, login, user_id, token_kind, keychain_ref, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    a.forge,
                    a.host,
                    a.login,
                    a.user_id,
                    a.token_kind,
                    a.keychain_ref,
                    ts_text(&a.created_at)
                ],
            )?;
            Ok(c.last_insert_rowid())
        })
        .await
    }

    /// In one transaction: delete the accounts `delete_ids`, insert `a`, and give
    /// it the watched `repos`. On any error nothing changes. Returns the new id.
    pub async fn replace_accounts(
        &self,
        delete_ids: Vec<i64>,
        a: NewAccount,
        repos: Vec<NewWatchedRepo>,
    ) -> DbResult<i64> {
        self.write(move |c| {
            let tx = c.transaction()?;
            for id in &delete_ids {
                tx.execute("DELETE FROM account WHERE id = ?1", [id])?;
            }
            tx.execute(
                "INSERT INTO account (forge, host, login, user_id, token_kind, keychain_ref, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    a.forge,
                    a.host,
                    a.login,
                    a.user_id,
                    a.token_kind,
                    a.keychain_ref,
                    ts_text(&a.created_at)
                ],
            )?;
            let id = tx.last_insert_rowid();
            for n in &repos {
                tx.execute(
                    "INSERT INTO watched_repo (account_id, owner, repo, enabled) \
                     VALUES (?1, ?2, ?3, ?4) \
                     ON CONFLICT (account_id, owner, repo) DO UPDATE SET enabled = excluded.enabled",
                    params![id, n.owner, n.repo, n.enabled],
                )?;
            }
            tx.commit()?;
            Ok(id)
        })
        .await
    }

    pub async fn list_accounts(&self) -> DbResult<Vec<Account>> {
        self.read(|c| {
            let mut st = c.prepare(
                "SELECT id, forge, host, login, user_id, token_kind, keychain_ref, created_at \
                 FROM account ORDER BY id",
            )?;
            st.query_map([], account_row)?.collect()
        })
        .await
    }

    /// Deletes the account; its watched repos and cached PRs go with it.
    pub async fn delete_account(&self, id: i64) -> DbResult<bool> {
        self.write(move |c| Ok(c.execute("DELETE FROM account WHERE id = ?1", [id])? > 0))
            .await
    }

    // watched repos

    /// Make the watched set of `account_id` equal to `repos`. Repos that stay
    /// keep their id, cursor and last activity; others are removed.
    pub async fn replace_watched_repos(
        &self,
        account_id: i64,
        repos: Vec<NewWatchedRepo>,
    ) -> DbResult<()> {
        self.write(move |c| {
            let tx = c.transaction()?;
            let existing: Vec<(i64, String, String)> = {
                let mut st = tx.prepare(
                    "SELECT id, owner, repo FROM watched_repo WHERE account_id = ?1",
                )?;
                st.query_map([account_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            for (id, owner, repo) in existing {
                if !repos.iter().any(|n| n.owner == owner && n.repo == repo) {
                    tx.execute("DELETE FROM watched_repo WHERE id = ?1", [id])?;
                }
            }
            for n in &repos {
                tx.execute(
                    "INSERT INTO watched_repo (account_id, owner, repo, enabled) \
                     VALUES (?1, ?2, ?3, ?4) \
                     ON CONFLICT (account_id, owner, repo) DO UPDATE SET enabled = excluded.enabled",
                    params![account_id, n.owner, n.repo, n.enabled],
                )?;
            }
            tx.commit()
        })
        .await
    }

    pub async fn list_watched_repos(&self, account_id: i64) -> DbResult<Vec<WatchedRepo>> {
        self.read(move |c| {
            let mut st = c.prepare(
                "SELECT id, account_id, owner, repo, enabled, sync_cursor, last_activity, checkout_path \
                 FROM watched_repo WHERE account_id = ?1 ORDER BY owner, repo",
            )?;
            st.query_map([account_id], watched_row)?.collect()
        })
        .await
    }

    /// Sets or clears the local clone of a watched repo. False when the repo is unknown.
    pub async fn set_checkout_path(&self, repo_id: i64, path: Option<&str>) -> DbResult<bool> {
        let path = path.map(str::to_string);
        self.write(move |c| {
            Ok(c.execute(
                "UPDATE watched_repo SET checkout_path = ?2 WHERE id = ?1",
                params![repo_id, path],
            )? > 0)
        })
        .await
    }

    // pr_cache

    pub async fn upsert_pr_cache(&self, rows: Vec<PrCacheRow>) -> DbResult<()> {
        self.write(move |c| {
            let tx = c.transaction()?;
            for r in &rows {
                tx.execute(
                    "INSERT INTO pr_cache (pr_key, account_id, head_sha, summary_json, sections_json, fetched_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                     ON CONFLICT (pr_key) DO UPDATE SET account_id = excluded.account_id, \
                       head_sha = excluded.head_sha, summary_json = excluded.summary_json, \
                       sections_json = excluded.sections_json, fetched_at = excluded.fetched_at",
                    params![
                        r.pr_key,
                        r.account_id,
                        r.head_sha,
                        r.summary_json,
                        r.sections_json,
                        ts_text(&r.fetched_at)
                    ],
                )?;
            }
            tx.commit()
        })
        .await
    }

    /// Make the cached set of `account_id` equal to `rows`, in one transaction.
    pub async fn replace_pr_cache(&self, account_id: i64, rows: Vec<PrCacheRow>) -> DbResult<()> {
        self.write(move |c| {
            let tx = c.transaction()?;
            tx.execute("DELETE FROM pr_cache WHERE account_id = ?1", [account_id])?;
            for r in &rows {
                tx.execute(
                    "INSERT INTO pr_cache (pr_key, account_id, head_sha, summary_json, sections_json, fetched_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                     ON CONFLICT (pr_key) DO UPDATE SET account_id = excluded.account_id, \
                       head_sha = excluded.head_sha, summary_json = excluded.summary_json, \
                       sections_json = excluded.sections_json, fetched_at = excluded.fetched_at",
                    params![
                        r.pr_key,
                        account_id,
                        r.head_sha,
                        r.summary_json,
                        r.sections_json,
                        ts_text(&r.fetched_at)
                    ],
                )?;
            }
            tx.commit()
        })
        .await
    }

    pub async fn list_pr_cache(&self, account_id: i64) -> DbResult<Vec<PrCacheRow>> {
        self.read(move |c| {
            let mut st = c.prepare(
                "SELECT pr_key, account_id, head_sha, summary_json, sections_json, fetched_at \
                 FROM pr_cache WHERE account_id = ?1 ORDER BY pr_key",
            )?;
            st.query_map([account_id], cache_row)?.collect()
        })
        .await
    }

    pub async fn delete_pr_cache_by_account(&self, account_id: i64) -> DbResult<usize> {
        self.write(move |c| c.execute("DELETE FROM pr_cache WHERE account_id = ?1", [account_id]))
            .await
    }

    // pr_local

    pub async fn get_pr_local(&self, pr_key: &str) -> DbResult<Option<PrLocal>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            c.query_row(
                &format!("SELECT {LOCAL_COLS} FROM pr_local WHERE pr_key = ?1"),
                [key],
                local_row,
            )
            .optional()
        })
        .await
    }

    pub async fn list_pr_local(&self) -> DbResult<Vec<PrLocal>> {
        self.read(|c| {
            let mut st = c.prepare(&format!(
                "SELECT {LOCAL_COLS} FROM pr_local ORDER BY pr_key"
            ))?;
            st.query_map([], local_row)?.collect()
        })
        .await
    }

    /// Set or clear `done_until_sha`.
    pub async fn set_done_until_sha(&self, pr_key: &str, sha: Option<String>) -> DbResult<()> {
        let key = pr_key.to_owned();
        self.write(move |c| {
            c.execute(
                "INSERT INTO pr_local (pr_key, done_until_sha) VALUES (?1, ?2) \
                 ON CONFLICT (pr_key) DO UPDATE SET done_until_sha = excluded.done_until_sha",
                params![key, sha],
            )
            .map(|_| ())
        })
        .await
    }

    /// Set or clear both snooze fields (time based, until-update based).
    pub async fn set_snooze(
        &self,
        pr_key: &str,
        snoozed_until: Option<Timestamp>,
        snooze_until_update_at: Option<Timestamp>,
    ) -> DbResult<()> {
        let key = pr_key.to_owned();
        let a = snoozed_until.as_ref().map(ts_text);
        let b = snooze_until_update_at.as_ref().map(ts_text);
        self.write(move |c| {
            c.execute(
                "INSERT INTO pr_local (pr_key, snoozed_until, snooze_until_update_at) \
                 VALUES (?1, ?2, ?3) \
                 ON CONFLICT (pr_key) DO UPDATE SET snoozed_until = excluded.snoozed_until, \
                   snooze_until_update_at = excluded.snooze_until_update_at",
                params![key, a, b],
            )
            .map(|_| ())
        })
        .await
    }

    /// Record that the review screen of `pr_key` was opened.
    pub async fn touch_last_opened(&self, pr_key: &str, at: Timestamp) -> DbResult<()> {
        let key = pr_key.to_owned();
        let at = ts_text(&at);
        self.write(move |c| {
            c.execute(
                "INSERT INTO pr_local (pr_key, last_opened_at) VALUES (?1, ?2) \
                 ON CONFLICT (pr_key) DO UPDATE SET last_opened_at = excluded.last_opened_at",
                params![key, at],
            )
            .map(|_| ())
        })
        .await
    }

    // metric events (local only, decision 21)

    pub async fn insert_metric_events(&self, events: Vec<NewMetricEvent>) -> DbResult<()> {
        if events.is_empty() {
            return Ok(());
        }
        self.write(move |c| {
            let tx = c.transaction()?;
            {
                let mut st = tx.prepare(
                    "INSERT INTO metric_event (pr_key, kind, visible_ms, path, at) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )?;
                for e in &events {
                    st.execute(params![
                        e.pr_key,
                        e.kind,
                        e.visible_ms,
                        e.path,
                        ts_text(&e.at)
                    ])?;
                }
            }
            tx.commit()
        })
        .await
    }

    pub async fn list_metric_events(&self, pr_key: &str) -> DbResult<Vec<StoredMetricEvent>> {
        let key = pr_key.to_owned();
        self.read(move |c| {
            let mut st = c.prepare(
                "SELECT pr_key, kind, visible_ms, path, at FROM metric_event \
                 WHERE pr_key = ?1 ORDER BY id",
            )?;
            st.query_map([key], |r| {
                Ok(StoredMetricEvent {
                    pr_key: r.get(0)?,
                    kind: r.get(1)?,
                    visible_ms: r.get(2)?,
                    path: r.get(3)?,
                    at: ts_col(r, 4)?,
                })
            })?
            .collect()
        })
        .await
    }

    // settings

    pub async fn get_setting(&self, key: &str) -> DbResult<Option<serde_json::Value>> {
        let key = key.to_owned();
        let raw: Option<String> = self
            .read(move |c| {
                c.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| {
                    r.get(0)
                })
                .optional()
            })
            .await?;
        Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
    }

    pub async fn set_setting(&self, key: &str, value: &serde_json::Value) -> DbResult<()> {
        let key = key.to_owned();
        let raw = serde_json::to_string(value)?;
        self.write(move |c| {
            c.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2) \
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, raw],
            )
            .map(|_| ())
        })
        .await
    }
}

fn connection_pragmas(c: &Connection) -> rusqlite::Result<()> {
    c.pragma_update(None, "foreign_keys", "ON")?;
    c.pragma_update(None, "synchronous", "NORMAL")?;
    c.busy_timeout(std::time::Duration::from_secs(5))
}

fn flatten(e: tokio_rusqlite::Error<DbError>) -> DbError {
    match e {
        tokio_rusqlite::Error::Error(e) => e,
        tokio_rusqlite::Error::ConnectionClosed => {
            DbError::Conn(tokio_rusqlite::Error::ConnectionClosed)
        }
        tokio_rusqlite::Error::Close((_, e)) => DbError::Sqlite(e),
        _ => DbError::Conn(tokio_rusqlite::Error::ConnectionClosed),
    }
}

/// Create the file with mode 0600 before SQLite does (WAL files inherit it).
fn create_private_file(path: &Path) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn new_account() -> NewAccount {
        NewAccount {
            forge: "github".into(),
            host: "github.com".into(),
            login: "octo".into(),
            user_id: "42".into(),
            token_kind: "classic".into(),
            keychain_ref: "github.com/octo".into(),
            created_at: ts("2026-01-02T03:04:05Z"),
        }
    }

    #[tokio::test]
    async fn a_database_from_a_newer_prr_is_refused_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prr.db");
        let newer = i64::try_from(migration_list().len()).unwrap() + 3;
        {
            let c = rusqlite::Connection::open(&path).unwrap();
            c.pragma_update(None, "user_version", newer).unwrap();
        }
        let before = std::fs::read(&path).unwrap();
        let err = Db::open(&path).await.expect_err("must refuse");
        assert!(
            matches!(err, DbError::NewerVersion { found, .. } if found == newer),
            "{err}"
        );
        let text = err.to_string();
        assert!(
            text.contains("newer prr") && text.contains("does not downgrade"),
            "{text}"
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "the file must not change"
        );
    }

    #[tokio::test]
    async fn backup_is_a_private_consistent_copy_and_replaces_an_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path().join("prr.db")).await.unwrap();
        db.set_setting("theme", &serde_json::json!("aqua"))
            .await
            .unwrap();
        let dest = dir.path().join("copy.db");
        std::fs::write(&dest, b"old junk").unwrap();
        db.backup_to(&dest).await.unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let copy = Db::open(&dest).await.unwrap();
        assert_eq!(
            copy.get_setting("theme").await.unwrap(),
            Some(serde_json::json!("aqua"))
        );
        // A destination that cannot be created is an error and leaves nothing behind.
        let bad = dir.path().join("no-such-dir").join("x.db");
        assert!(db.backup_to(&bad).await.is_err());
        assert!(!bad.exists());
    }

    #[tokio::test]
    async fn open_creates_0600_wal_and_migrates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prr.db");
        let db = Db::open(&path).await.unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let (version, mode, fk, tables) = db
            .write(|c| {
                let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
                let m: String = c.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
                let fk: i64 = c.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
                let mut st = c.prepare(
                    "SELECT name FROM sqlite_master WHERE type = 'table' \
                     AND name NOT LIKE 'sqlite_%' ORDER BY name",
                )?;
                let t: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
                Ok((v, m, fk, t))
            })
            .await
            .unwrap();
        assert_eq!(version, 10);
        assert_eq!(mode, "wal");
        assert_eq!(fk, 1);
        assert_eq!(
            tables,
            [
                "account",
                "action_log",
                "ai_finding",
                "ai_run",
                "bulk_item",
                "bulk_run",
                "bulk_step",
                "chat_message",
                "chat_session",
                "cluster",
                "cluster_member",
                "draft_comment",
                "draft_review",
                "file_viewed",
                "metric_event",
                "metric_followup",
                "metric_pr",
                "pr_cache",
                "pr_local",
                "pr_tag",
                "setting",
                "submit_step",
                "watched_author",
                "watched_group",
                "watched_repo"
            ]
        );
        drop(db);
        // reopen: migration is a no-op, data stays
        let db = Db::open(&path).await.unwrap();
        db.insert_account(new_account()).await.unwrap();
        assert_eq!(db.list_accounts().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn accounts_round_trip_and_cascade() {
        let db = Db::open_in_memory().await.unwrap();
        let id = db.insert_account(new_account()).await.unwrap();
        let list = db.list_accounts().await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, id);
        assert_eq!(list[0].login, "octo");
        assert_eq!(list[0].created_at, ts("2026-01-02T03:04:05Z"));

        db.replace_watched_repos(
            id,
            vec![NewWatchedRepo {
                owner: "o".into(),
                repo: "r".into(),
                enabled: true,
            }],
        )
        .await
        .unwrap();
        assert!(db.delete_account(id).await.unwrap());
        assert!(!db.delete_account(id).await.unwrap());
        assert!(db.list_accounts().await.unwrap().is_empty());
        assert!(db.list_watched_repos(id).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn watched_repos_replace_set() {
        let db = Db::open_in_memory().await.unwrap();
        let id = db.insert_account(new_account()).await.unwrap();
        let repo = |o: &str, r: &str, e: bool| NewWatchedRepo {
            owner: o.into(),
            repo: r.into(),
            enabled: e,
        };
        db.replace_watched_repos(id, vec![repo("a", "x", true), repo("a", "y", true)])
            .await
            .unwrap();
        let first = db.list_watched_repos(id).await.unwrap();
        assert_eq!(first.len(), 2);
        assert!(first[0].sync_cursor.is_none() && first[0].last_activity.is_none());

        db.replace_watched_repos(id, vec![repo("a", "y", false), repo("b", "z", true)])
            .await
            .unwrap();
        let second = db.list_watched_repos(id).await.unwrap();
        let names: Vec<_> = second
            .iter()
            .map(|w| (w.owner.as_str(), w.repo.as_str(), w.enabled))
            .collect();
        assert_eq!(names, [("a", "y", false), ("b", "z", true)]);
        // kept row keeps its id
        assert_eq!(second[0].id, first[1].id);

        // checkout path survives a replace
        assert!(
            db.set_checkout_path(second[0].id, Some("/home/me/y"))
                .await
                .unwrap()
        );
        db.replace_watched_repos(id, vec![repo("a", "y", true), repo("b", "z", true)])
            .await
            .unwrap();
        let third = db.list_watched_repos(id).await.unwrap();
        assert_eq!(third[0].checkout_path.as_deref(), Some("/home/me/y"));
        assert!(third[1].checkout_path.is_none());
        assert!(db.set_checkout_path(third[0].id, None).await.unwrap());
        assert!(!db.set_checkout_path(9999, None).await.unwrap());
        assert!(
            db.list_watched_repos(id).await.unwrap()[0]
                .checkout_path
                .is_none()
        );
    }

    #[tokio::test]
    async fn pr_cache_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        let a = db.insert_account(new_account()).await.unwrap();
        let row = |key: &str, sha: &str| PrCacheRow {
            pr_key: key.into(),
            account_id: a,
            head_sha: sha.into(),
            summary_json: "{}".into(),
            sections_json: "[]".into(),
            fetched_at: ts("2026-02-03T04:05:06Z"),
        };
        db.upsert_pr_cache(vec![row("k1", "s1"), row("k2", "s2")])
            .await
            .unwrap();
        db.upsert_pr_cache(vec![row("k1", "s9")]).await.unwrap();
        let list = db.list_pr_cache(a).await.unwrap();
        assert_eq!(list, vec![row("k1", "s9"), row("k2", "s2")]);
        assert_eq!(db.delete_pr_cache_by_account(a).await.unwrap(), 2);
        assert!(db.list_pr_cache(a).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn replace_pr_cache_swaps_the_set() {
        let db = Db::open_in_memory().await.unwrap();
        let a = db.insert_account(new_account()).await.unwrap();
        let row = |key: &str, sha: &str| PrCacheRow {
            pr_key: key.into(),
            account_id: a,
            head_sha: sha.into(),
            summary_json: "{}".into(),
            sections_json: "[]".into(),
            fetched_at: ts("2026-02-03T04:05:06Z"),
        };
        db.replace_pr_cache(a, vec![row("k1", "s1"), row("k2", "s2")])
            .await
            .unwrap();
        db.replace_pr_cache(a, vec![row("k2", "s3"), row("k3", "s4")])
            .await
            .unwrap();
        assert_eq!(
            db.list_pr_cache(a).await.unwrap(),
            vec![row("k2", "s3"), row("k3", "s4")]
        );
        db.replace_pr_cache(a, vec![]).await.unwrap();
        assert!(db.list_pr_cache(a).await.unwrap().is_empty());
        assert_eq!(db.schema_version().await.unwrap(), 10);
    }

    #[tokio::test]
    async fn metric_events_and_last_opened() {
        let db = Db::open_in_memory().await.unwrap();
        db.insert_metric_events(vec![
            NewMetricEvent {
                pr_key: "k".into(),
                kind: "open".into(),
                visible_ms: None,
                path: None,
                at: ts("2026-03-01T09:00:00Z"),
            },
            NewMetricEvent {
                pr_key: "k".into(),
                kind: "focus".into(),
                visible_ms: Some(1500),
                path: Some("a.rs".into()),
                at: ts("2026-03-01T09:01:00Z"),
            },
        ])
        .await
        .unwrap();
        db.insert_metric_events(vec![]).await.unwrap();
        let got = db.list_metric_events("k").await.unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].kind, "focus");
        assert_eq!(got[1].visible_ms, Some(1500));
        assert!(db.list_metric_events("other").await.unwrap().is_empty());

        db.set_done_until_sha("k", Some("abc".into()))
            .await
            .unwrap();
        db.touch_last_opened("k", ts("2026-03-02T00:00:00Z"))
            .await
            .unwrap();
        db.touch_last_opened("new", ts("2026-03-03T00:00:00Z"))
            .await
            .unwrap();
        let k = db.get_pr_local("k").await.unwrap().unwrap();
        assert_eq!(k.last_opened_at, Some(ts("2026-03-02T00:00:00Z")));
        assert_eq!(k.done_until_sha.as_deref(), Some("abc"));
        assert!(db.get_pr_local("new").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn pr_local_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        assert!(db.get_pr_local("k").await.unwrap().is_none());
        db.set_done_until_sha("k", Some("abc".into()))
            .await
            .unwrap();
        db.set_snooze(
            "k",
            Some(ts("2026-03-01T09:00:00Z")),
            Some(ts("2026-03-02T00:00:00Z")),
        )
        .await
        .unwrap();
        let got = db.get_pr_local("k").await.unwrap().unwrap();
        assert_eq!(got.done_until_sha.as_deref(), Some("abc"));
        assert_eq!(got.snoozed_until, Some(ts("2026-03-01T09:00:00Z")));
        assert_eq!(got.snooze_until_update_at, Some(ts("2026-03-02T00:00:00Z")));

        db.set_done_until_sha("k", None).await.unwrap();
        db.set_snooze("k", None, None).await.unwrap();
        let got = db.get_pr_local("k").await.unwrap().unwrap();
        assert_eq!(
            got,
            PrLocal {
                pr_key: "k".into(),
                ..Default::default()
            }
        );
        assert_eq!(db.list_pr_local().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn settings_round_trip() {
        let db = Db::open_in_memory().await.unwrap();
        assert!(db.get_setting("theme").await.unwrap().is_none());
        db.set_setting("theme", &serde_json::json!("raycast"))
            .await
            .unwrap();
        db.set_setting("theme", &serde_json::json!({"a": [1, 2]}))
            .await
            .unwrap();
        assert_eq!(
            db.get_setting("theme").await.unwrap(),
            Some(serde_json::json!({"a": [1, 2]}))
        );
    }

    #[tokio::test]
    async fn replace_accounts_is_atomic() {
        let db = Db::open_in_memory().await.unwrap();
        let old = db.insert_account(new_account()).await.unwrap();
        let repo = || NewWatchedRepo {
            owner: "o".into(),
            repo: "r".into(),
            enabled: true,
        };
        // Injected failure: inserting watched repos aborts, after the old row was deleted.
        db.write(|c| {
            c.execute_batch(
                "CREATE TRIGGER boom BEFORE INSERT ON watched_repo \
                 BEGIN SELECT RAISE(ABORT, 'injected'); END;",
            )
        })
        .await
        .unwrap();
        let mut next = new_account();
        next.keychain_ref = "github.com/octo#2".into();
        assert!(
            db.replace_accounts(vec![old], next.clone(), vec![repo()])
                .await
                .is_err()
        );
        let left = db.list_accounts().await.unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, old);
        assert_eq!(left[0].keychain_ref, "github.com/octo");

        db.write(|c| c.execute_batch("DROP TRIGGER boom"))
            .await
            .unwrap();
        let id = db
            .replace_accounts(vec![old], next, vec![repo()])
            .await
            .unwrap();
        let now = db.list_accounts().await.unwrap();
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].id, id);
        assert_eq!(db.list_watched_repos(id).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn file_db_reader_sees_writer() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path().join("prr.db")).await.unwrap();
        db.set_setting("k", &serde_json::json!(1)).await.unwrap();
        assert_eq!(
            db.get_setting("k").await.unwrap(),
            Some(serde_json::json!(1))
        );
    }
}
