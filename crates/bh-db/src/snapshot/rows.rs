use super::schema::{quote_ident, table_columns};
use crate::types::{DbError, OrderDir, TableColumn, TablePage};
use rusqlite::types::ValueRef;
use rusqlite::Connection;
use serde_json::{Map, Value};

pub(super) fn value_to_json(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => Value::from(f),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Value::from(format!("<{} bytes>", b.len())),
    }
}

fn escape_like_literal(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn normalized_search(search: Option<&str>) -> Option<String> {
    let trimmed = search.map(str::trim).unwrap_or("");
    if trimmed.is_empty() {
        return None;
    }
    Some(format!("%{}%", escape_like_literal(trimmed)))
}

fn resolve_order(
    table: &str,
    columns: &[TableColumn],
    order_by: Option<&str>,
    order_dir: Option<OrderDir>,
) -> Result<Option<(String, OrderDir)>, DbError> {
    match (order_by, order_dir) {
        (None, None) => Ok(None),
        (Some(col), Some(dir)) => match columns.iter().find(|c| c.name == col) {
            Some(found) => Ok(Some((found.name.clone(), dir))),
            None => {
                let valid = columns
                    .iter()
                    .map(|c| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                Err(DbError::Other(format!(
                    "cannot order {table} by '{col}': not a column of this table; valid columns: {valid}"
                )))
            }
        },
        (Some(_), None) | (None, Some(_)) => Err(DbError::Other(
            "order_by and order_dir must be provided together".into(),
        )),
    }
}

pub fn table_rows(
    conn: &Connection,
    table: &str,
    limit: i64,
    offset: i64,
    search: Option<&str>,
    order_by: Option<&str>,
    order_dir: Option<OrderDir>,
) -> Result<TablePage, DbError> {
    let columns = table_columns(conn, table)?;
    let order = resolve_order(table, &columns, order_by, order_dir)?;
    let quoted = quote_ident(table);

    let (where_clause, mut params): (String, Vec<rusqlite::types::Value>) =
        match normalized_search(search) {
            Some(pattern) if !columns.is_empty() => {
                let predicates = columns
                    .iter()
                    .map(|c| format!("CAST({} AS TEXT) LIKE ? ESCAPE '\\'", quote_ident(&c.name)))
                    .collect::<Vec<_>>()
                    .join(" OR ");
                let params = columns
                    .iter()
                    .map(|_| rusqlite::types::Value::Text(pattern.clone()))
                    .collect::<Vec<_>>();
                (format!(" WHERE {predicates}"), params)
            }
            _ => (String::new(), Vec::new()),
        };

    let total_rows: i64 = conn
        .query_row(
            &format!("SELECT COUNT(*) FROM {quoted}{where_clause}"),
            rusqlite::params_from_iter(params.iter()),
            |row| row.get(0),
        )
        .map_err(|e| DbError::Other(format!("count rows of {table}: {e}")))?;

    let order_clause = match &order {
        Some((col, dir)) => format!(
            " ORDER BY {} {}",
            quote_ident(col),
            match dir {
                OrderDir::Asc => "ASC",
                OrderDir::Desc => "DESC",
            }
        ),
        None => String::new(),
    };
    params.push(rusqlite::types::Value::Integer(limit));
    params.push(rusqlite::types::Value::Integer(offset));

    let mut stmt = conn
        .prepare(&format!(
            "SELECT * FROM {quoted}{where_clause}{order_clause} LIMIT ? OFFSET ?"
        ))
        .map_err(|e| DbError::Other(format!("read rows of {table}: {e}")))?;
    let column_names: Vec<String> = stmt.column_names().iter().map(|n| n.to_string()).collect();
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params.iter()), |row| {
            let mut object = Map::with_capacity(column_names.len());
            for (idx, name) in column_names.iter().enumerate() {
                object.insert(name.clone(), value_to_json(row.get_ref(idx)?));
            }
            Ok(Value::Object(object))
        })
        .map_err(|e| DbError::Other(format!("read rows of {table}: {e}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| DbError::Other(format!("read rows of {table}: {e}")))?;
    Ok(TablePage {
        columns,
        rows,
        total_rows,
        offset,
        limit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::test_support::*;
    use crate::snapshot::schema::tables;

    #[test]
    fn maps_null_integer_real_text_and_blob_values() {
        let dir = temp_dir("values");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute(
            "CREATE TABLE t (id INTEGER, note TEXT, ratio REAL, payload BLOB)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO t VALUES (1, ?1, 1.5, X'CAFEBABE01')",
            ["ñandú 数据库"],
        )
        .unwrap();
        conn.execute("INSERT INTO t VALUES (NULL, NULL, NULL, NULL)", [])
            .unwrap();

        let page = table_rows(&conn, "t", 10, 0, None, None, None).unwrap();
        assert_eq!(page.total_rows, 2);
        assert_eq!(page.rows[0]["id"], 1);
        assert_eq!(page.rows[0]["note"], "ñandú 数据库");
        assert_eq!(page.rows[0]["ratio"], 1.5);
        assert_eq!(page.rows[0]["payload"], "<5 bytes>");
        assert_eq!(page.rows[1]["id"], Value::Null);
        assert_eq!(page.rows[1]["note"], Value::Null);
        assert_eq!(page.rows[1]["ratio"], Value::Null);
        assert_eq!(page.rows[1]["payload"], Value::Null);

        let columns = table_columns(&conn, "t").unwrap();
        assert_eq!(
            columns,
            vec![
                TableColumn {
                    name: "id".into(),
                    decl_type: Some("INTEGER".into())
                },
                TableColumn {
                    name: "note".into(),
                    decl_type: Some("TEXT".into())
                },
                TableColumn {
                    name: "ratio".into(),
                    decl_type: Some("REAL".into())
                },
                TableColumn {
                    name: "payload".into(),
                    decl_type: Some("BLOB".into())
                },
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paginates_rows_with_exact_totals() {
        let dir = temp_dir("pages");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE nums (n INTEGER)", []).unwrap();
        for i in 0..7 {
            conn.execute("INSERT INTO nums VALUES (?1)", [i]).unwrap();
        }

        let first = table_rows(&conn, "nums", 3, 0, None, None, None).unwrap();
        assert_eq!(first.total_rows, 7);
        assert_eq!(first.rows.len(), 3);
        assert_eq!(first.rows[0]["n"], 0);
        assert_eq!(first.offset, 0);
        assert_eq!(first.limit, 3);

        let second = table_rows(&conn, "nums", 3, 3, None, None, None).unwrap();
        assert_eq!(second.rows.len(), 3);
        assert_eq!(second.rows[0]["n"], 3);

        let last = table_rows(&conn, "nums", 3, 6, None, None, None).unwrap();
        assert_eq!(last.rows.len(), 1);
        assert_eq!(last.rows[0]["n"], 6);

        let beyond = table_rows(&conn, "nums", 3, 60, None, None, None).unwrap();
        assert_eq!(beyond.total_rows, 7);
        assert!(beyond.rows.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quotes_exotic_table_and_column_names() {
        let dir = temp_dir("quoting");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE \"weird \"\"quoted\"\" name\" (v INTEGER)", [])
            .unwrap();
        conn.execute("INSERT INTO \"weird \"\"quoted\"\" name\" VALUES (1)", [])
            .unwrap();
        conn.execute("CREATE TABLE \"order\" (\"select\" INTEGER)", [])
            .unwrap();
        conn.execute("INSERT INTO \"order\" VALUES (2)", [])
            .unwrap();

        let summaries = tables(&conn).unwrap();
        let names: Vec<&str> = summaries.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"order"));
        assert!(names.contains(&"weird \"quoted\" name"));
        assert_eq!(
            summaries
                .iter()
                .find(|s| s.name == "order")
                .unwrap()
                .row_count,
            Some(1)
        );

        let page = table_rows(&conn, "weird \"quoted\" name", 10, 0, None, None, None).unwrap();
        assert_eq!(page.total_rows, 1);
        assert_eq!(page.rows[0]["v"], 1);
        assert_eq!(page.columns[0].name, "v");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_table_returns_not_found() {
        let dir = temp_dir("notfound");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE real (v INTEGER)", []).unwrap();
        let err = table_rows(&conn, "nope; DROP TABLE real", 10, 0, None, None, None).unwrap_err();
        assert!(matches!(err, DbError::NotFound(m) if m.contains("nope")));
        let err = table_columns(&conn, "also missing").unwrap_err();
        assert!(matches!(err, DbError::NotFound(_)));
        assert!(conn
            .query_row("SELECT COUNT(*) FROM real", [], |r| r.get::<_, i64>(0))
            .is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_matches_case_insensitively_across_text_and_numeric_columns() {
        let (dir, conn) = users_db("search-ci");
        let page = table_rows(&conn, "users", 50, 0, Some("ada"), None, None).unwrap();
        assert_eq!(page.total_rows, 1);
        assert_eq!(names(&page), vec!["Ada Lovelace"]);

        let page = table_rows(&conn, "users", 50, 0, Some("ADA"), None, None).unwrap();
        assert_eq!(page.total_rows, 1);

        let page = table_rows(&conn, "users", 50, 0, Some("hamilton"), None, None).unwrap();
        assert_eq!(page.total_rows, 1);
        assert_eq!(names(&page), vec!["Margaret Hamilton"]);

        let page = table_rows(&conn, "users", 50, 0, Some("1"), None, None).unwrap();
        assert_eq!(page.total_rows, 2);
        let ids: Vec<i64> = page
            .rows
            .iter()
            .map(|r| r["id"].as_i64().unwrap())
            .collect();
        assert_eq!(ids, vec![1, 10]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_treats_like_wildcards_as_literals() {
        let (dir, conn) = users_db("search-literal");

        let page = table_rows(&conn, "users", 50, 0, Some("x%y"), None, None).unwrap();
        assert_eq!(page.total_rows, 1);
        assert_eq!(names(&page), vec!["Ada Lovelace"]);

        let page = table_rows(&conn, "users", 50, 0, Some("x_y"), None, None).unwrap();
        assert_eq!(page.total_rows, 1);
        assert_eq!(names(&page), vec!["LINUS torvalds"]);

        let page = table_rows(&conn, "users", 50, 0, Some("a\\b"), None, None).unwrap();
        assert_eq!(page.total_rows, 1);
        assert_eq!(names(&page), vec!["Margaret Hamilton"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_without_hits_returns_empty_page_and_zero_total() {
        let (dir, conn) = users_db("search-empty");
        let page = table_rows(&conn, "users", 50, 0, Some("zzz-not-there"), None, None).unwrap();
        assert_eq!(page.total_rows, 0);
        assert!(page.rows.is_empty());

        let page = table_rows(&conn, "users", 50, 0, Some("   "), None, None).unwrap();
        assert_eq!(page.total_rows, 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_skips_rows_with_only_null_cells_like_null_is_null() {
        let dir = temp_dir("search-null");
        let path = dir.join("app.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE nulls (a TEXT, b TEXT)", []).unwrap();
        conn.execute("INSERT INTO nulls VALUES (NULL, NULL)", []).unwrap();
        conn.execute("INSERT INTO nulls VALUES ('found', NULL)", []).unwrap();
        conn.execute("INSERT INTO nulls VALUES (NULL, 'needle')", [])
            .unwrap();

        for term in ["needle", "found", "n"] {
            let page = table_rows(&conn, "nulls", 50, 0, Some(term), None, None).unwrap();
            assert!(page.rows.iter().all(|r| !r["a"].is_null() || !r["b"].is_null()));
            match term {
                "needle" => assert_eq!(page.total_rows, 1),
                "found" => assert_eq!(page.total_rows, 1),
                "n" => assert_eq!(page.total_rows, 2),
                _ => unreachable!(),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn orders_text_and_numeric_columns_in_both_directions() {
        let (dir, conn) = users_db("order");

        let page = table_rows(
            &conn,
            "users",
            50,
            0,
            None,
            Some("id"),
            Some(OrderDir::Asc),
        )
        .unwrap();
        let ids: Vec<i64> = page.rows.iter().map(|r| r["id"].as_i64().unwrap()).collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 9, 10]);

        let page = table_rows(
            &conn,
            "users",
            50,
            0,
            None,
            Some("id"),
            Some(OrderDir::Desc),
        )
        .unwrap();
        let ids: Vec<i64> = page.rows.iter().map(|r| r["id"].as_i64().unwrap()).collect();
        assert_eq!(ids, vec![10, 9, 4, 3, 2, 1]);

        let page = table_rows(
            &conn,
            "users",
            50,
            0,
            None,
            Some("name"),
            Some(OrderDir::Asc),
        )
        .unwrap();
        assert_eq!(
            names(&page).first().map(String::as_str),
            Some("Ada Lovelace")
        );
        assert_eq!(names(&page).last().map(String::as_str), Some("linus beta"));

        let page = table_rows(
            &conn,
            "users",
            50,
            0,
            None,
            Some("name"),
            Some(OrderDir::Desc),
        )
        .unwrap();
        assert_eq!(names(&page).first().map(String::as_str), Some("linus beta"));
        assert_eq!(
            names(&page).last().map(String::as_str),
            Some("Ada Lovelace")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_order_column_error_lists_valid_columns() {
        let (dir, conn) = users_db("order-invalid");
        let err = table_rows(
            &conn,
            "users",
            50,
            0,
            None,
            Some("DROP TABLE users"),
            Some(OrderDir::Asc),
        )
        .unwrap_err();
        assert!(matches!(err, DbError::Other(ref m) if m.contains("valid columns")
            && m.contains("id") && m.contains("name") && m.contains("note")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn order_column_and_direction_must_come_together() {
        let (dir, conn) = users_db("order-pair");
        let err = table_rows(&conn, "users", 50, 0, None, Some("id"), None).unwrap_err();
        assert!(matches!(err, DbError::Other(ref m) if m.contains("together")));
        let err = table_rows(&conn, "users", 50, 0, None, None, Some(OrderDir::Asc))
            .unwrap_err();
        assert!(matches!(err, DbError::Other(ref m) if m.contains("together")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_order_and_pagination_combine() {
        let (dir, conn) = users_db("combine");
        let page = table_rows(
            &conn,
            "users",
            1,
            1,
            Some("linus"),
            Some("id"),
            Some(OrderDir::Desc),
        )
        .unwrap();
        assert_eq!(page.total_rows, 2);
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0]["id"], 4);
        assert_eq!(page.rows[0]["name"], "LINUS torvalds");
        assert_eq!(page.offset, 1);
        assert_eq!(page.limit, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
