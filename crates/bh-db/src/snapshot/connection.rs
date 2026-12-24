use crate::types::DbError;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

pub fn open_snapshot(path: &Path) -> Result<Connection, DbError> {
    Connection::open(path)
        .map_err(|e| DbError::Other(format!("open snapshot {}: {e}", path.display())))
}

pub fn open_snapshot_rw(path: &Path) -> Result<Connection, DbError> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| DbError::Other(format!("open snapshot {}: {e}", path.display())))
}

pub fn checkpoint(conn: &Connection) -> Result<(), DbError> {
    let busy: i64 = conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
        .map_err(|e| DbError::Other(format!("wal checkpoint: {e}")))?;
    if busy != 0 {
        return Err(DbError::Other(
            "wal checkpoint busy: another connection holds the snapshot".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::test_support::*;
    use crate::snapshot::{query::run_mutation, rows::table_rows};

    #[test]
    fn wal_only_rows_are_visible_in_copied_snapshot() {
        let dir = temp_dir("wal");
        let src = dir.join("app.db");
        let conn = Connection::open(&src).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        conn.execute("CREATE TABLE items (v TEXT)", []).unwrap();
        for i in 0..5 {
            conn.execute("INSERT INTO items VALUES (?1)", [format!("row-{i}")])
                .unwrap();
        }

        let copy_dir = dir.join("copy");
        std::fs::create_dir_all(&copy_dir).unwrap();
        for suffix in ["", "-wal", "-shm"] {
            let from = dir.join(format!("app.db{suffix}"));
            if from.exists() {
                std::fs::copy(from, copy_dir.join(format!("app.db{suffix}"))).unwrap();
            }
        }
        assert!(copy_dir.join("app.db-wal").exists());

        let snap = open_snapshot(&copy_dir.join("app.db")).unwrap();
        let page = table_rows(&snap, "items", 100, 0, None, None, None).unwrap();
        assert_eq!(page.total_rows, 5);
        assert_eq!(page.rows.len(), 5);
        assert_eq!(page.rows[4]["v"], "row-4");

        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_snapshot_rw_requires_existing_file() {
        let dir = temp_dir("rw-missing");
        let err = open_snapshot_rw(&dir.join("nope.db")).unwrap_err();
        assert!(err.to_string().contains("open snapshot"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_snapshot_rw_writes_and_reads_back() {
        let (dir, conn) = users_db("rw-roundtrip");
        drop(conn);
        let rw = open_snapshot_rw(&dir.join("app.db")).unwrap();
        run_mutation(&rw, "INSERT INTO users VALUES (99, 'rw', NULL)").unwrap();
        let name: String = rw
            .query_row("SELECT name FROM users WHERE id = 99", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "rw");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn checkpoint_truncates_wal_after_writes() {
        let dir = temp_dir("m-checkpoint");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        conn.execute("CREATE TABLE t (v TEXT)", []).unwrap();
        for i in 0..10 {
            conn.execute("INSERT INTO t VALUES (?1)", [format!("row-{i}")])
                .unwrap();
        }
        let wal = dir.join("app.db-wal");
        assert!(wal.exists() && wal.metadata().unwrap().len() > 0);

        checkpoint(&conn).unwrap();

        assert!(!wal.exists() || wal.metadata().unwrap().len() == 0);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 10);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn checkpoint_succeeds_on_non_wal_database() {
        let (dir, conn) = users_db("m-checkpoint-delete");
        checkpoint(&conn).unwrap();
        assert_eq!(user_count(&conn), 6);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
