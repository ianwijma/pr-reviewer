use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;

fn migrations() -> rusqlite_migration::Migrations<'static> {
    use rusqlite_migration::{Migrations, M};
    Migrations::new(vec![
        M::up(include_str!("../migrations/V1__create_pr.sql")),
        M::up(include_str!("../migrations/V2__add_pr_state.sql")),
    ])
}

fn db_path(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.db"));
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", p.display()));
    }
    p
}

fn columns(conn: &Connection) -> Vec<String> {
    let mut stmt = conn.prepare("PRAGMA table_info(pr)").unwrap();
    stmt.query_map([], |r| r.get::<_, String>(1))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

// ---------- R1: migrations ----------

// (the refinery proof is in refinery-check/, different rusqlite version)
#[test]
fn r1_rusqlite_migration_two_migrations_then_noop() {
    let migrations = migrations();
    // Checked at test time: all migrations are valid on an in-memory DB.
    migrations.validate().unwrap();

    let mut conn = Connection::open(db_path("rusqlite_migration")).unwrap();
    migrations.to_latest(&mut conn).unwrap();
    let v1: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    migrations.to_latest(&mut conn).unwrap(); // no-op
    let v2: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!((v1, v2), (2, 2));
    assert_eq!(columns(&conn), ["id", "title", "state"]);
}

// ---------- R2: async patterns, WAL ----------

const WRITERS: usize = 8;
const ROWS_PER_WRITER: usize = 50;

fn init_wal(path: &PathBuf) {
    let mut conn = Connection::open(path).unwrap();
    let mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0)).unwrap();
    assert_eq!(mode, "wal");
    migrations().to_latest(&mut conn).unwrap();
}

/// Pattern A: one Mutex-guarded writer connection + short-lived reader
/// connections, all inside `spawn_blocking`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r2_spawn_blocking_mutex_writer_plus_reader_connections() {
    let path = db_path("blocking");
    init_wal(&path);

    let writer = Arc::new(Mutex::new(Connection::open(&path).unwrap()));
    let mut tasks = Vec::new();
    for w in 0..WRITERS {
        let writer = writer.clone();
        tasks.push(tokio::spawn(async move {
            for i in 0..ROWS_PER_WRITER {
                let writer = writer.clone();
                tokio::task::spawn_blocking(move || {
                    let conn = writer.lock().unwrap();
                    conn.execute(
                        "INSERT INTO pr (title) VALUES (?1)",
                        [format!("w{w}-{i}")],
                    )
                    .unwrap();
                })
                .await
                .unwrap();
            }
        }));
    }
    // Concurrent readers: own connection per task (WAL: readers do not block the writer).
    for _ in 0..WRITERS {
        let path = path.clone();
        tasks.push(tokio::spawn(async move {
            for _ in 0..ROWS_PER_WRITER {
                let path = path.clone();
                tokio::task::spawn_blocking(move || {
                    let conn = Connection::open(path).unwrap();
                    conn.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
                    let _: i64 = conn.query_row("SELECT count(*) FROM pr", [], |r| r.get(0)).unwrap();
                })
                .await
                .unwrap();
            }
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    let n: i64 = writer.lock().unwrap().query_row("SELECT count(*) FROM pr", [], |r| r.get(0)).unwrap();
    assert_eq!(n as usize, WRITERS * ROWS_PER_WRITER);
}

/// Pattern B: `tokio-rusqlite` (one dedicated thread per Connection; clones share it).
/// A second Connection is used for reads (WAL allows concurrent reader).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r2_tokio_rusqlite_writer_and_reader() {
    let path = db_path("tokio_rusqlite");
    init_wal(&path);

    let writer = tokio_rusqlite::Connection::open(&path).await.unwrap();
    let reader = tokio_rusqlite::Connection::open(&path).await.unwrap();
    let mut tasks = Vec::new();
    for w in 0..WRITERS {
        let writer = writer.clone();
        tasks.push(tokio::spawn(async move {
            for i in 0..ROWS_PER_WRITER {
                writer
                    .call(move |conn| {
                        conn.execute("INSERT INTO pr (title) VALUES (?1)", [format!("w{w}-{i}")])?;
                        Ok::<_, tokio_rusqlite::Error>(())
                    })
                    .await
                    .unwrap();
            }
        }));
    }
    for _ in 0..WRITERS {
        let reader = reader.clone();
        tasks.push(tokio::spawn(async move {
            for _ in 0..ROWS_PER_WRITER {
                let _: i64 = reader
                    .call(|conn| {
                        Ok::<_, tokio_rusqlite::Error>(conn.query_row("SELECT count(*) FROM pr", [], |r| r.get(0))?)
                    })
                    .await
                    .unwrap();
            }
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    let n: i64 = reader
        .call(|conn| Ok::<_, tokio_rusqlite::Error>(conn.query_row("SELECT count(*) FROM pr", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(n as usize, WRITERS * ROWS_PER_WRITER);
}
