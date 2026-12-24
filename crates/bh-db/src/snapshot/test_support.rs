use crate::types::{DbError, TablePage};
use rusqlite::Connection;
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

pub(super) fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "bh-db-snap-{}-{tag}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub(super) fn seed_users(conn: &Connection) {
    conn.execute(
        "CREATE TABLE users (id INTEGER, name TEXT, note TEXT)",
        [],
    )
    .unwrap();
    let rows: Vec<(i64, &str, Option<&str>)> = vec![
        (1, "Ada Lovelace", Some("x%y")),
        (2, "grace hopper", Some("xzy")),
        (3, "Alan Turing", None),
        (4, "LINUS torvalds", Some("x_y")),
        (9, "Margaret Hamilton", Some("a\\b")),
        (10, "linus beta", Some("plain")),
    ];
    for (id, name, note) in rows {
        conn.execute(
            "INSERT INTO users VALUES (?1, ?2, ?3)",
            rusqlite::params![id, name, note],
        )
        .unwrap();
    }
}

pub(super) fn users_db(tag: &str) -> (std::path::PathBuf, Connection) {
    let dir = temp_dir(tag);
    let path = dir.join("app.db");
    let conn = Connection::open(&path).unwrap();
    seed_users(&conn);
    (dir, conn)
}

pub(super) fn names(page: &TablePage) -> Vec<String> {
    page.rows
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_string())
        .collect()
}

pub(super) fn user_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
        .unwrap()
}

pub(super) fn assert_read_only_rejection(err: &DbError, keyword: &str) {
    match err {
        DbError::Other(m) => assert!(
            m.contains("read-only") && m.contains(keyword),
            "unexpected error message: {m}"
        ),
        other => panic!("expected DbError::Other, got {other:?}"),
    }
}
