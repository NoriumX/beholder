use crate::types::{DbError, TableColumn, TableSchema, TableSummary};
use rusqlite::Connection;

pub(super) fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(super) fn table_exists(conn: &Connection, table: &str) -> Result<bool, DbError> {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get::<_, i64>(0),
    )
    .map(|count| count > 0)
    .map_err(|e| DbError::Other(format!("lookup table {table}: {e}")))
}

pub fn tables(conn: &Connection) -> Result<Vec<TableSummary>, DbError> {
    let mut stmt = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name",
        )
        .map_err(|e| DbError::Other(format!("list tables: {e}")))?;
    let names: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| DbError::Other(format!("list tables: {e}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| DbError::Other(format!("list tables: {e}")))?;
    drop(stmt);
    let mut summaries = Vec::with_capacity(names.len());
    for name in names {
        let count = conn
            .query_row(
                &format!("SELECT COUNT(*) FROM {}", quote_ident(&name)),
                [],
                |row| row.get::<_, i64>(0),
            )
            .ok();
        summaries.push(TableSummary {
            name,
            row_count: count,
        });
    }
    Ok(summaries)
}

pub fn table_columns(conn: &Connection, table: &str) -> Result<Vec<TableColumn>, DbError> {
    if !table_exists(conn, table)? {
        return Err(DbError::NotFound(format!(
            "table {table} not found in snapshot"
        )));
    }
    let sql = format!("PRAGMA table_info({})", quote_ident(table));
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| DbError::Other(format!("table_info {table}: {e}")))?;
    let columns = stmt
        .query_map([], |row| {
            Ok(TableColumn {
                name: row.get::<_, String>(1)?,
                decl_type: row.get::<_, Option<String>>(2)?,
            })
        })
        .map_err(|e| DbError::Other(format!("table_info {table}: {e}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| DbError::Other(format!("table_info {table}: {e}")))?;
    Ok(columns)
}

pub fn schema(conn: &Connection) -> Result<Vec<TableSchema>, DbError> {
    let summaries = tables(conn)?;
    let mut schemas = Vec::with_capacity(summaries.len());
    for summary in summaries {
        let columns = match table_columns(conn, &summary.name) {
            Ok(columns) => columns,
            Err(DbError::NotFound(_)) => continue,
            Err(_) if summary.row_count.is_none() => continue,
            Err(e) => return Err(e),
        };
        schemas.push(TableSchema {
            name: summary.name,
            row_count: summary.row_count,
            columns,
        });
    }
    Ok(schemas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::test_support::*;

    #[test]
    fn tables_excludes_sqlite_internals_and_reports_counts() {
        let dir = temp_dir("tables");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE beta (v TEXT)", []).unwrap();
        conn.execute("INSERT INTO beta VALUES ('x')", []).unwrap();
        conn.execute("INSERT INTO beta VALUES ('y')", []).unwrap();
        conn.execute("CREATE TABLE alpha (v TEXT)", []).unwrap();
        conn.execute("INSERT INTO alpha VALUES ('x')", []).unwrap();
        conn.execute(
            "CREATE TABLE counters (id INTEGER PRIMARY KEY AUTOINCREMENT, v TEXT)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO counters (v) VALUES ('x')", [])
            .unwrap();

        let summaries = tables(&conn).unwrap();
        assert_eq!(
            summaries,
            vec![
                TableSummary {
                    name: "alpha".into(),
                    row_count: Some(1)
                },
                TableSummary {
                    name: "beta".into(),
                    row_count: Some(2)
                },
                TableSummary {
                    name: "counters".into(),
                    row_count: Some(1)
                },
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn conn_with_broken_virtual_table(tag: &str) -> (std::path::PathBuf, Connection) {
        let dir = temp_dir(tag);
        let conn = Connection::open(dir.join("app.db")).unwrap();
        conn.execute("CREATE TABLE good (v TEXT)", []).unwrap();
        conn.execute("INSERT INTO good VALUES ('x')", []).unwrap();
        conn.execute("CREATE TABLE zlast (v TEXT)", []).unwrap();
        conn.execute("INSERT INTO zlast VALUES ('x')", []).unwrap();
        conn.execute("INSERT INTO zlast VALUES ('y')", []).unwrap();
        conn.execute(
            "CREATE VIRTUAL TABLE broken USING fts4(x, tokenize=simple)",
            [],
        )
        .unwrap();
        conn.execute_batch("PRAGMA writable_schema = ON;").unwrap();
        conn.execute(
            "UPDATE sqlite_master SET sql = replace(sql, 'tokenize=simple', 'tokenize=icu') WHERE name = 'broken'",
            [],
        )
        .unwrap();
        drop(conn);
        let conn = Connection::open(dir.join("app.db")).unwrap();
        (dir, conn)
    }

    #[test]
    fn tables_survives_table_whose_row_count_fails() {
        let (dir, conn) = conn_with_broken_virtual_table("tables-broken");
        let summaries = tables(&conn).unwrap();
        let names: Vec<&str> = summaries.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"good") && names.contains(&"zlast"), "{names:?}");
        let good = summaries.iter().find(|s| s.name == "good").unwrap();
        assert_eq!(good.row_count, Some(1));
        let broken = summaries.iter().find(|s| s.name == "broken");
        if let Some(broken) = broken {
            assert_eq!(broken.row_count, None);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_survives_table_whose_row_count_fails() {
        let (dir, conn) = conn_with_broken_virtual_table("schema-broken");
        let schemas = schema(&conn).unwrap();
        let names: Vec<&str> = schemas.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"good") && names.contains(&"zlast"), "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_reports_tables_with_row_counts_and_full_column_lists() {
        let dir = temp_dir("schema-multi");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE users (id INTEGER, name TEXT)", [])
            .unwrap();
        conn.execute("INSERT INTO users VALUES (1, 'ada')", [])
            .unwrap();
        conn.execute("INSERT INTO users VALUES (2, 'grace')", [])
            .unwrap();
        conn.execute("CREATE TABLE events (kind TEXT)", [])
            .unwrap();
        conn.execute("INSERT INTO events VALUES ('tap')", [])
            .unwrap();

        let schemas = schema(&conn).unwrap();
        assert_eq!(
            schemas,
            vec![
                TableSchema {
                    name: "events".into(),
                    row_count: Some(1),
                    columns: vec![TableColumn {
                        name: "kind".into(),
                        decl_type: Some("TEXT".into()),
                    }],
                },
                TableSchema {
                    name: "users".into(),
                    row_count: Some(2),
                    columns: vec![
                        TableColumn {
                            name: "id".into(),
                            decl_type: Some("INTEGER".into()),
                        },
                        TableColumn {
                            name: "name".into(),
                            decl_type: Some("TEXT".into()),
                        },
                    ],
                },
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_preserves_declared_column_order() {
        let dir = temp_dir("schema-order");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE t (beta TEXT, alpha INTEGER, gamma REAL)", [])
            .unwrap();

        let schemas = schema(&conn).unwrap();
        let names: Vec<&str> = schemas[0]
            .columns
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(names, vec!["beta", "alpha", "gamma"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_returns_quoted_and_odd_table_names_as_stored() {
        let dir = temp_dir("schema-odd");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE \"odd table\" (v TEXT)", [])
            .unwrap();
        conn.execute("CREATE TABLE \"order\" (v TEXT)", [])
            .unwrap();
        conn.execute("CREATE TABLE \"MixedCase\" (v TEXT)", [])
            .unwrap();

        let schemas = schema(&conn).unwrap();
        let names: Vec<&str> = schemas.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["MixedCase", "odd table", "order"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_on_empty_database_returns_empty_vec() {
        let dir = temp_dir("schema-empty");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        assert_eq!(schema(&conn).unwrap(), vec![]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_omits_table_dropped_between_calls() {
        let dir = temp_dir("schema-dropped");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE keep (v TEXT)", []).unwrap();
        conn.execute("CREATE TABLE drop_me (v TEXT)", [])
            .unwrap();

        let first = schema(&conn).unwrap();
        assert_eq!(first.len(), 2);

        conn.execute("DROP TABLE drop_me", []).unwrap();
        let second = schema(&conn).unwrap();
        let names: Vec<&str> = second.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["keep"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn table_columns_on_dropped_table_returns_not_found() {
        let dir = temp_dir("schema-notfound");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE gone (v TEXT)", []).unwrap();
        conn.execute("DROP TABLE gone", []).unwrap();
        let err = table_columns(&conn, "gone").unwrap_err();
        assert!(matches!(err, DbError::NotFound(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
