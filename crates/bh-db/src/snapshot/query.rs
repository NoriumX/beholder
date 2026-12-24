use super::rows::value_to_json;
use crate::types::{DbError, MutationResult, QueryResult};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::Connection;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn with_deadline<T>(
    conn: &Connection,
    deadline: Duration,
    label: &str,
    f: impl FnOnce() -> Result<T, DbError>,
) -> Result<T, DbError> {
    let end = Instant::now() + deadline;
    let fired = Arc::new(AtomicBool::new(false));
    let flag = fired.clone();
    conn.progress_handler(
        1000,
        Some(move || {
            if Instant::now() >= end {
                flag.store(true, Ordering::SeqCst);
                true
            } else {
                false
            }
        }),
    );
    let result = f();
    conn.progress_handler(0, None::<fn() -> bool>);
    match result {
        Err(_) if fired.load(Ordering::SeqCst) => Err(DbError::Other(format!(
            "{label}: statement exceeded the {} ms deadline and was interrupted",
            deadline.as_millis()
        ))),
        other => other,
    }
}

pub const QUERY_ROW_CAP: usize = 500;
pub const QUERY_DEADLINE: Duration = Duration::from_secs(5);

pub(crate) fn leading_word(sql: &str) -> &str {
    let mut rest = sql;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '(');
        if let Some(after) = rest.strip_prefix("--") {
            rest = after.split_once('\n').map_or("", |(_, tail)| tail);
        } else if let Some(after) = rest.strip_prefix("/*") {
            rest = after.split_once("*/").map_or("", |(_, tail)| tail);
        } else {
            break;
        }
    }
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    &rest[..end]
}

fn is_read_keyword(word: &str) -> bool {
    ["select", "with", "values"]
        .iter()
        .any(|k| word.eq_ignore_ascii_case(k))
}

fn read_only_authorizer(ctx: AuthContext<'_>) -> Authorization {
    match ctx.action {
        AuthAction::Select
        | AuthAction::Read { .. }
        | AuthAction::Function { .. }
        | AuthAction::Recursive => Authorization::Allow,
        _ => Authorization::Deny,
    }
}

pub fn run_query(conn: &Connection, sql: &str) -> Result<QueryResult, DbError> {
    run_query_with_deadline(conn, sql, QUERY_DEADLINE)
}

fn run_query_with_deadline(
    conn: &Connection,
    sql: &str,
    deadline: Duration,
) -> Result<QueryResult, DbError> {
    with_deadline(conn, deadline, "read-only console", || {
        run_query_inner(conn, sql)
    })
}

fn run_query_inner(conn: &Connection, sql: &str) -> Result<QueryResult, DbError> {
    let started = std::time::Instant::now();
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Err(DbError::Other(
            "read-only console: statement is empty; only SELECT statements are allowed".into(),
        ));
    }
    let word = leading_word(trimmed);
    if !is_read_keyword(word) {
        return Err(DbError::Other(format!(
            "read-only console: only SELECT statements are allowed; rejected '{word}'"
        )));
    }
    conn.authorizer(Some(read_only_authorizer));
    let wrapped;
    let text = if trimmed.starts_with('(') {
        wrapped = format!("SELECT * FROM {trimmed}");
        wrapped.as_str()
    } else {
        trimmed
    };
    let prepared = conn.prepare(text);
    conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    let mut stmt = prepared.map_err(|e| {
        DbError::Other(format!("read-only console: prepare rejected the statement: {e}"))
    })?;
    if !stmt.readonly() {
        return Err(DbError::Other(
            "read-only console: statement is not read-only".into(),
        ));
    }
    let column_names: Vec<String> = stmt.column_names().iter().map(|n| n.to_string()).collect();
    let column_count = column_names.len();
    let mut rows_out: Vec<Vec<Value>> = Vec::new();
    let mut truncated = false;
    let mut rows = stmt
        .query([])
        .map_err(|e| DbError::Other(format!("read-only console: run failed: {e}")))?;
    loop {
        let row = rows
            .next()
            .map_err(|e| DbError::Other(format!("read-only console: run failed: {e}")))?;
        let Some(row) = row else {
            break;
        };
        if rows_out.len() >= QUERY_ROW_CAP {
            truncated = true;
            break;
        }
        let mut cells = Vec::with_capacity(column_count);
        for idx in 0..column_count {
            let value = row
                .get_ref(idx)
                .map_err(|e| DbError::Other(format!("read-only console: read cell: {e}")))?;
            cells.push(value_to_json(value));
        }
        rows_out.push(cells);
    }
    let row_count = rows_out.len();
    Ok(QueryResult {
        columns: column_names,
        rows: rows_out,
        row_count,
        truncated,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

pub fn run_mutation(conn: &Connection, sql: &str) -> Result<MutationResult, DbError> {
    run_mutation_with_deadline(conn, sql, QUERY_DEADLINE)
}

fn run_mutation_with_deadline(
    conn: &Connection,
    sql: &str,
    deadline: Duration,
) -> Result<MutationResult, DbError> {
    with_deadline(conn, deadline, "edit mode", || run_mutation_inner(conn, sql))
}

fn run_mutation_inner(conn: &Connection, sql: &str) -> Result<MutationResult, DbError> {
    let started = std::time::Instant::now();
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Err(DbError::Other(
            "edit mode: statement is empty; write statements only".into(),
        ));
    }
    conn.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS beholder_change_reset (x);\nDELETE FROM beholder_change_reset;",
    )
    .map_err(|e| DbError::Other(format!("edit mode: reset change counter: {e}")))?;
    let changes = conn
        .execute(trimmed, [])
        .map_err(|e| match e {
            rusqlite::Error::ExecuteReturnedResults => DbError::Other(
                "edit mode runs write statements only; run reads with the console in read mode or use the run button"
                    .into(),
            ),
            rusqlite::Error::MultipleStatement => {
                DbError::Other("edit mode runs one statement at a time".into())
            }
            other => DbError::Other(format!("edit mode: run failed: {other}")),
        })? as u64;
    Ok(MutationResult {
        changes,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::schema::table_exists;
    use crate::snapshot::test_support::*;

    #[test]
    fn run_query_select_returns_columns_and_rows() {
        let (dir, conn) = users_db("q-select");
        let res = run_query(&conn, "SELECT id, name FROM users ORDER BY id").unwrap();
        assert_eq!(res.columns, vec!["id", "name"]);
        assert_eq!(res.row_count, 6);
        assert_eq!(res.rows.len(), 6);
        assert_eq!(res.rows[0][0], 1);
        assert_eq!(res.rows[0][1], "Ada Lovelace");
        assert_eq!(res.rows[5][0], 10);
        assert!(!res.truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_select_on_empty_table_returns_columns_without_rows() {
        let dir = temp_dir("q-empty-table");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE blank (a INTEGER, b TEXT)", [])
            .unwrap();
        let res = run_query(&conn, "SELECT * FROM blank").unwrap();
        assert_eq!(res.columns, vec!["a", "b"]);
        assert_eq!(res.row_count, 0);
        assert!(res.rows.is_empty());
        assert!(!res.truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_rejects_insert() {
        let (dir, conn) = users_db("q-insert");
        let err = run_query(&conn, "INSERT INTO users VALUES (99, 'x', NULL)").unwrap_err();
        assert_read_only_rejection(&err, "INSERT");
        assert_eq!(user_count(&conn), 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_rejects_update() {
        let (dir, conn) = users_db("q-update");
        let err = run_query(&conn, "UPDATE users SET name = 'x' WHERE id = 1").unwrap_err();
        assert_read_only_rejection(&err, "UPDATE");
        let name: String = conn
            .query_row("SELECT name FROM users WHERE id = 1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "Ada Lovelace");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_rejects_delete() {
        let (dir, conn) = users_db("q-delete");
        let err = run_query(&conn, "DELETE FROM users").unwrap_err();
        assert_read_only_rejection(&err, "DELETE");
        assert_eq!(user_count(&conn), 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_rejects_drop_table() {
        let (dir, conn) = users_db("q-drop");
        let err = run_query(&conn, "DROP TABLE users").unwrap_err();
        assert_read_only_rejection(&err, "DROP");
        assert!(table_exists(&conn, "users").unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_rejects_create_table() {
        let (dir, conn) = users_db("q-create");
        let err = run_query(&conn, "CREATE TABLE evil (v TEXT)").unwrap_err();
        assert_read_only_rejection(&err, "CREATE");
        assert!(!table_exists(&conn, "evil").unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_rejects_pragma_and_attach() {
        let (dir, conn) = users_db("q-pragma");
        let err = run_query(&conn, "PRAGMA journal_mode = WAL").unwrap_err();
        assert_read_only_rejection(&err, "PRAGMA");
        let err = run_query(&conn, "ATTACH DATABASE 'x.db' AS x").unwrap_err();
        assert_read_only_rejection(&err, "ATTACH");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_rejects_multiple_statements() {
        let (dir, conn) = users_db("q-multi");
        let err = run_query(&conn, "SELECT 1; DROP TABLE users").unwrap_err();
        assert_read_only_rejection(&err, "read-only console");
        assert!(matches!(err, DbError::Other(ref m) if m.contains("not authorized")));
        assert!(table_exists(&conn, "users").unwrap());
        let err = run_query(&conn, "SELECT 1; SELECT 2").unwrap_err();
        assert_read_only_rejection(&err, "read-only console");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_caps_rows_at_500_and_reports_truncation() {
        let dir = temp_dir("q-cap");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE big (n INTEGER)", []).unwrap();
        conn.execute("CREATE TABLE exact (n INTEGER)", []).unwrap();
        for i in 0..503 {
            conn.execute("INSERT INTO big VALUES (?1)", [i]).unwrap();
        }
        for i in 0..500 {
            conn.execute("INSERT INTO exact VALUES (?1)", [i]).unwrap();
        }
        let res = run_query(&conn, "SELECT n FROM big ORDER BY n").unwrap();
        assert_eq!(res.row_count, 500);
        assert_eq!(res.rows.len(), 500);
        assert!(res.truncated);
        assert_eq!(res.rows[0][0], 0);
        assert_eq!(res.rows[499][0], 499);
        let res = run_query(&conn, "SELECT n FROM exact ORDER BY n").unwrap();
        assert_eq!(res.row_count, 500);
        assert_eq!(res.rows.len(), 500);
        assert!(!res.truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_maps_blob_and_null_cells() {
        let dir = temp_dir("q-cells");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE t (payload BLOB, note TEXT)", [])
            .unwrap();
        conn.execute("INSERT INTO t VALUES (X'CAFEBABE01', NULL)", [])
            .unwrap();
        let res = run_query(&conn, "SELECT payload, note FROM t").unwrap();
        assert_eq!(res.rows[0][0], "<5 bytes>");
        assert_eq!(res.rows[0][1], Value::Null);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_reports_sqlite_errors_with_message() {
        let (dir, conn) = users_db("q-sqlerr");
        let err = run_query(&conn, "SELECT * FROM missing_table").unwrap_err();
        assert!(matches!(err, DbError::Other(ref m) if m.contains("no such table")));
        let err = run_query(&conn, "SELECT n FROM users WHERE").unwrap_err();
        assert!(matches!(err, DbError::Other(ref m) if m.len() > "read-only console: prepare rejected the statement: ".len()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_empty_blank_and_lookalike_prefixes_are_rejected() {
        let (dir, conn) = users_db("q-prefix");
        for sql in ["", "   ", "; SELECT 1", "SELECTED 1", "SELECTION"] {
            let err = run_query(&conn, sql).unwrap_err();
            assert!(matches!(err, DbError::Other(ref m) if m.contains("read-only console")), "sql {sql:?}");
        }
        let res = run_query(&conn, "select 1").unwrap();
        assert_eq!(res.columns, vec!["1"]);
        assert_eq!(res.row_count, 1);
        assert_eq!(res.rows[0][0], 1);
        let res = run_query(&conn, "  \n\t SELECT * FROM users LIMIT 2").unwrap();
        assert_eq!(res.row_count, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_accepts_with_comments_parens_and_values() {
        let (dir, conn) = users_db("q-forms");
        for sql in [
            "WITH c AS (SELECT 1 AS x) SELECT * FROM c",
            "-- note\nSELECT 1",
            "/* c */ SELECT 1",
            "(SELECT 1)",
            "VALUES (1)",
        ] {
            let res = run_query(&conn, sql).unwrap_or_else(|e| panic!("sql {sql:?}: {e}"));
            assert_eq!(res.row_count, 1, "sql {sql:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_still_rejects_writes_behind_with_and_comments() {
        let (dir, conn) = users_db("q-forms-write");
        for sql in [
            "WITH x AS (SELECT 1) DELETE FROM users",
            "WITH x AS (SELECT 1) INSERT INTO users VALUES (99, 'a', NULL)",
            "/* c */ DELETE FROM users",
            "-- c\nUPDATE users SET name = 'z'",
        ] {
            let err = run_query(&conn, sql).unwrap_err();
            assert!(matches!(err, DbError::Other(ref m) if m.contains("read-only console")), "sql {sql:?}");
        }
        assert_eq!(user_count(&conn), 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_query_interrupts_runaway_recursion_after_deadline() {
        let (dir, conn) = users_db("q-deadline");
        let started = Instant::now();
        let err = run_query_with_deadline(
            &conn,
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c",
            Duration::from_millis(200),
        )
        .unwrap_err();
        assert!(matches!(err, DbError::Other(ref m) if m.contains("deadline")), "{err:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(run_query(&conn, "select 1").unwrap().row_count, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_mutation_interrupts_runaway_statement_after_deadline() {
        let (dir, conn) = users_db("m-deadline");
        let err = run_mutation_with_deadline(
            &conn,
            "UPDATE users SET id = (WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c)",
            Duration::from_millis(200),
        )
        .unwrap_err();
        assert!(matches!(err, DbError::Other(ref m) if m.contains("deadline")), "{err:?}");
        assert_eq!(user_count(&conn), 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_mutation_inserts_updates_deletes_and_reports_changes() {
        let (dir, conn) = users_db("m-roundtrip");
        let res = run_mutation(&conn, "INSERT INTO users VALUES (20, 'new', NULL)").unwrap();
        assert_eq!(res.changes, 1);
        let res = run_mutation(&conn, "UPDATE users SET note = 'n' WHERE id <= 2").unwrap();
        assert_eq!(res.changes, 2);
        let res = run_mutation(&conn, "DELETE FROM users WHERE id = 20").unwrap();
        assert_eq!(res.changes, 1);
        assert_eq!(user_count(&conn), 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_mutation_creates_alters_and_drops() {
        let (dir, conn) = users_db("m-ddl");
        let res = run_mutation(&conn, "CREATE TABLE extra (v TEXT)").unwrap();
        assert_eq!(res.changes, 0);
        let res = run_mutation(&conn, "INSERT INTO extra VALUES ('x')").unwrap();
        assert_eq!(res.changes, 1);
        let res = run_mutation(&conn, "ALTER TABLE extra ADD COLUMN w TEXT").unwrap();
        assert_eq!(res.changes, 0);
        let res = run_mutation(&conn, "DROP TABLE extra").unwrap();
        assert_eq!(res.changes, 0);
        assert!(!table_exists(&conn, "extra").unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_mutation_reports_elapsed_and_zero_change_writes() {
        let (dir, conn) = users_db("m-elapsed");
        let res = run_mutation(&conn, "UPDATE users SET note = NULL WHERE id = -1").unwrap();
        assert_eq!(res.changes, 0);
        assert!(res.elapsed_ms < 5_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_mutation_rejects_row_returning_statement_with_guidance() {
        let (dir, conn) = users_db("m-select");
        for sql in [
            "SELECT * FROM users",
            "EXPLAIN SELECT * FROM users",
            "PRAGMA table_info(users)",
        ] {
            let err = run_mutation(&conn, sql).unwrap_err();
            assert!(
                matches!(err, DbError::Other(ref m) if m.contains("write statements only")
                    && m.contains("read mode")),
                "sql {sql:?} gave: {err}"
            );
        }
        assert_eq!(user_count(&conn), 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_mutation_rejects_multiple_statements() {
        let (dir, conn) = users_db("m-multi");
        let err = run_mutation(&conn, "UPDATE users SET note = NULL; UPDATE users SET note = 'x'")
            .unwrap_err();
        assert!(matches!(err, DbError::Other(ref m) if m.contains("one statement")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_mutation_rejects_empty_statement() {
        let (dir, conn) = users_db("m-empty");
        for sql in ["", "   ", "\n"] {
            let err = run_mutation(&conn, sql).unwrap_err();
            assert!(matches!(err, DbError::Other(ref m) if m.contains("empty")));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_mutation_reports_sqlite_errors_without_applying() {
        let (dir, conn) = users_db("m-sqlerr");
        let err = run_mutation(&conn, "UPDATE missing SET v = 1").unwrap_err();
        assert!(matches!(err, DbError::Other(ref m) if m.contains("no such table")));
        let err = run_mutation(&conn, "INSERT INTO users VALUES (1)").unwrap_err();
        assert!(
            matches!(err, DbError::Other(ref m) if m.contains("edit mode: run failed"))
        );
        assert_eq!(user_count(&conn), 6);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
