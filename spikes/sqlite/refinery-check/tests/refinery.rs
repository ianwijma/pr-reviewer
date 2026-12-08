use std::path::PathBuf;

use rusqlite::Connection;

mod embedded {
    // Same two SQL files as the main spike (V<n>__name.sql naming is refinery's convention).
    refinery::embed_migrations!("../migrations");
}

#[test]
fn r1_refinery_two_migrations_then_noop() {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("refinery.db");
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", p.display()));
    }
    let mut conn = Connection::open(&p).unwrap();

    let first = embedded::migrations::runner().run(&mut conn).unwrap();
    assert_eq!(first.applied_migrations().len(), 2);

    let second = embedded::migrations::runner().run(&mut conn).unwrap();
    assert_eq!(second.applied_migrations().len(), 0, "re-run must be a no-op");

    let mut stmt = conn.prepare("PRAGMA table_info(pr)").unwrap();
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(cols, ["id", "title", "state"]);
    // refinery keeps its own bookkeeping table
    let n: i64 = conn
        .query_row("SELECT count(*) FROM refinery_schema_history", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2);
}
