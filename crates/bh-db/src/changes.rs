use crate::{run_mutation, snapshot_dir, DbError, MutationResult};
use bh_device::CommandRunner;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::Value;
use rusqlite::Connection;
use std::fmt::Write;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Changes {
    steps: Vec<(String, String)>,
    local_only: bool,
}

fn sql_error(e: rusqlite::Error) -> DbError {
    DbError::Other(format!("Cannot stage database edit: {e}"))
}

fn ident(s: &str) -> Result<String, DbError> {
    if s.contains(['\r', '\n', '\0']) {
        return Err(DbError::Other("Invalid table or column name".into()));
    }
    Ok(format!("\"{}\"", s.replace('"', "\"\"")))
}

fn hex(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(encoded, "{byte:02x}").unwrap();
    }
    encoded
}

fn text(value: &str) -> String {
    format!("CAST(X'{}' AS TEXT)", hex(value.as_bytes()))
}

fn literal(value: &Value) -> Result<String, DbError> {
    Ok(match value {
        Value::Null => "NULL".into(),
        Value::Text(s) => text(s),
        Value::Blob(b) => format!("X'{}'", hex(b)),
        Value::Integer(i) => i.to_string(),
        Value::Real(n) if n.is_finite() => format!("{n:e}"),
        Value::Real(_) => {
            return Err(DbError::Other(
                "Non-finite numbers cannot be applied".into(),
            ))
        }
    })
}

fn target(conn: &Connection, sql: &str) -> Result<Option<String>, DbError> {
    let table = Arc::new(Mutex::new(None));
    let found = table.clone();
    conn.authorizer(Some(move |ctx: AuthContext<'_>| {
        if ctx.accessor.is_none() && ctx.database_name == Some("main") {
            match ctx.action {
                AuthAction::Insert { table_name }
                | AuthAction::Delete { table_name }
                | AuthAction::Update { table_name, .. } => {
                    found
                        .lock()
                        .unwrap()
                        .get_or_insert_with(|| table_name.to_owned());
                }
                _ => {}
            }
        }
        Authorization::Allow
    }));
    let result = conn.prepare(sql).map(drop);
    conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    result.map_err(sql_error)?;
    let name = table.lock().unwrap().take();
    Ok(name.filter(|s| !s.starts_with("sqlite_")))
}

struct Table {
    name: String,
    columns: Vec<String>,
    key: Vec<usize>,
    schema: String,
}

impl Table {
    fn read(conn: &Connection, table: &str) -> Result<Self, DbError> {
        let name = ident(table)?;
        let schema: String = conn
            .query_row(
                "SELECT sql FROM main.sqlite_master WHERE type='table' AND name=?1",
                [table],
                |r| r.get(0),
            )
            .map_err(sql_error)?;
        let mut columns = Vec::new();
        let mut key = Vec::new();
        let mut stmt = conn
            .prepare("SELECT name, pk FROM pragma_table_info(?1) ORDER BY cid")
            .map_err(sql_error)?;
        let mut rows = stmt.query([table]).map_err(sql_error)?;
        while let Some(row) = rows.next().map_err(sql_error)? {
            if row.get::<_, i32>(1).map_err(sql_error)? != 0 {
                key.push(columns.len());
            }
            columns.push(ident(&row.get::<_, String>(0).map_err(sql_error)?)?);
        }
        if key.is_empty() {
            let alias = ["_rowid_", "rowid", "oid"]
                .into_iter()
                .find(|a| {
                    !columns
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(&format!("\"{a}\"")))
                })
                .ok_or_else(|| {
                    DbError::Other("This table has no accessible row identity".into())
                })?;
            columns.push(alias.into());
        }
        Ok(Self {
            name,
            columns,
            key,
            schema,
        })
    }

    fn track(&self, conn: &Connection) -> Result<(), DbError> {
        let fields = (0..self.columns.len() * 2)
            .map(|i| format!("v{i}"))
            .collect::<Vec<_>>()
            .join(",");
        conn.execute_batch(&format!("CREATE TEMP TABLE __bh_rows(op,{fields})"))
            .map_err(sql_error)?;
        for op in ["INSERT", "UPDATE", "DELETE"] {
            let mut values = Vec::new();
            for (side, empty) in [("OLD", op == "INSERT"), ("NEW", op == "DELETE")] {
                for col in &self.columns {
                    values.push(if empty {
                        "NULL".into()
                    } else {
                        format!("{side}.{col}")
                    });
                }
            }
            conn.execute_batch(&format!(
                "CREATE TEMP TRIGGER __bh_{op} AFTER {op} ON main.{} BEGIN INSERT INTO __bh_rows VALUES ('{op}', {}); END;",
                self.name, values.join(","))).map_err(sql_error)?;
        }
        Ok(())
    }

    fn change(
        &self,
        op: &str,
        old: &[Value],
        new: &[Value],
    ) -> Result<Option<(String, String)>, DbError> {
        let table = &self.name;
        let mut set = Vec::new();
        let mut check = Vec::new();
        let mut fields = Vec::new();
        let keys = if self.key.is_empty() {
            vec![self.columns.len() - 1]
        } else {
            self.key.clone()
        };
        let full =
            op == "DELETE" || self.key.is_empty() || keys.iter().any(|&i| old[i] == Value::Null);
        for (i, col) in self.columns.iter().enumerate() {
            let changed = old[i] != new[i];
            if op == "UPDATE" && changed {
                set.push(format!("{col}={}", literal(&new[i])?));
                fields.push(col.as_str());
            }
            if op != "INSERT" && (full || changed || keys.contains(&i)) {
                let before = literal(&old[i])?;
                check.push(format!(
                    "typeof({col})=typeof({before}) AND {col} COLLATE BINARY IS {before}"
                ));
            }
        }
        let identity = if op == "INSERT" { new } else { old };
        let key = keys
            .iter()
            .map(|&i| match identity[i] {
                Value::Integer(n) => format!("{}={n}", self.columns[i]),
                _ => self.columns[i].clone(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        let label = format!("{op} {table} ({key}) {}", fields.join(", "));
        let predicate = check.join(" AND ");
        let sql = match op {
            "INSERT" => {
                let values = new.iter().map(literal).collect::<Result<Vec<_>, _>>()?;
                format!(
                    "INSERT OR ABORT INTO main.{table} ({}) VALUES ({});",
                    self.columns.join(","),
                    values.join(",")
                )
            }
            "DELETE" => format!("DELETE FROM main.{table} WHERE {predicate};"),
            _ if set.is_empty() => return Ok(None),
            _ => format!(
                "UPDATE OR ABORT main.{table} SET {} WHERE {predicate};",
                set.join(",")
            ),
        };
        Ok(Some((label, sql)))
    }
}

impl Changes {
    pub fn local_only(&self) -> bool {
        self.local_only
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub fn stage(&mut self, conn: &mut Connection, sql: &str) -> Result<MutationResult, DbError> {
        let word = crate::snapshot::leading_word(sql).to_ascii_uppercase();
        let ddl = matches!(word.as_str(), "CREATE" | "ALTER" | "DROP");
        if ddl && !self.is_empty() {
            return Err(DbError::Other(
                "Apply or revert pending row edits before changing the local schema.".into(),
            ));
        }
        if ddl || self.local_only {
            let result = run_mutation(conn, sql)?;
            self.local_only = true;
            return Ok(result);
        }
        self.record(conn, sql, true)
    }

    pub fn preview(conn: &mut Connection, sql: &str) -> Result<Self, DbError> {
        let sql = sql.trim().strip_suffix(';').unwrap_or(sql.trim());
        let word = crate::snapshot::leading_word(sql).to_ascii_uppercase();
        if !matches!(word.as_str(), "INSERT" | "UPDATE" | "DELETE") || sql.contains(';') {
            return Err(DbError::Other(
                "Preview requires a single INSERT, UPDATE or DELETE without embedded semicolons"
                    .into(),
            ));
        }
        let mut changes = Self::default();
        changes.record(conn, sql, false)?;
        if changes.is_empty() {
            return Err(DbError::Other("No rows would change".into()));
        }
        Ok(changes)
    }

    pub fn review(&self) -> Vec<&str> {
        self.steps
            .iter()
            .take(50)
            .map(|(label, _)| label.trim())
            .collect()
    }

    fn record(
        &mut self,
        conn: &mut Connection,
        sql: &str,
        persist: bool,
    ) -> Result<MutationResult, DbError> {
        let tx = conn.transaction().map_err(sql_error)?;
        let name = target(&tx, sql)?.ok_or_else(|| {
            DbError::Other("Only row changes can be applied. Use INSERT, UPDATE or DELETE.".into())
        })?;
        let table = Table::read(&tx, &name)?;
        table.track(&tx)?;
        let result = run_mutation(&tx, sql)?;
        let mut pending = Vec::new();
        let mut size = 0;
        {
            let mut stmt = tx
                .prepare("SELECT * FROM temp.__bh_rows ORDER BY rowid")
                .map_err(sql_error)?;
            let mut rows = stmt.query([]).map_err(sql_error)?;
            while let Some(row) = rows.next().map_err(sql_error)? {
                let op = row.get::<_, String>(0).map_err(sql_error)?;
                let values = (1..=table.columns.len() * 2)
                    .map(|i| row.get::<_, Value>(i))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(sql_error)?;
                let (old, new) = values.split_at(table.columns.len());
                if let Some((label, change)) = table.change(&op, old, new)? {
                    let mut statement = format!(
                        "INSERT INTO temp.__bh_guard VALUES (1,total_changes()+1);\n{change}"
                    );
                    if pending.is_empty() {
                        statement = format!("INSERT OR ROLLBACK INTO temp.__bh_guard(ok) VALUES (EXISTS(SELECT 1 FROM main.sqlite_master WHERE type='table' AND name={} AND sql={}));\n{statement}",text(&name),text(&table.schema));
                    }
                    size += statement.len();
                    if size > 8 * 1024 * 1024 || pending.len() >= 10000 {
                        return Err(DbError::Other(
                            "Edit too large. Split the query into smaller batches.".into(),
                        ));
                    }
                    pending.push((label, statement));
                }
            }
        }
        tx.execute_batch("DROP TRIGGER temp.__bh_INSERT; DROP TRIGGER temp.__bh_UPDATE; DROP TRIGGER temp.__bh_DELETE; DROP TABLE temp.__bh_rows;").map_err(sql_error)?;
        if persist {
            tx.commit().map_err(sql_error)?;
        } else {
            tx.rollback().map_err(sql_error)?;
        }
        let changes = pending.len() as u64;
        self.steps.extend(pending);
        Ok(MutationResult { changes, ..result })
    }

    fn script(&self) -> Result<String, DbError> {
        if self.is_empty() {
            return Err(DbError::Other("No pending row changes".into()));
        }
        let mut script = String::from("PRAGMA busy_timeout=2000;\nPRAGMA foreign_keys=ON;\nBEGIN IMMEDIATE;\nCREATE TEMP TABLE __bh_guard(ok INTEGER CHECK(ok=1), before_count INTEGER);\n");
        for (i, (_, statement)) in self.steps.iter().enumerate() {
            writeln!(script,"SELECT 'bh:{i}';\n{statement}\nINSERT OR ROLLBACK INTO temp.__bh_guard(ok) VALUES (changes()=1 AND total_changes()=(SELECT before_count+1 FROM temp.__bh_guard ORDER BY rowid DESC LIMIT 1));").unwrap();
        }
        script.push_str("COMMIT;\nSELECT 'bh:ok';\n");
        Ok(script)
    }

    pub fn apply(
        &self,
        runner: &dyn CommandRunner,
        serial: &str,
        package: &str,
        db_name: &str,
    ) -> Result<(), DbError> {
        snapshot_dir(std::path::Path::new(""), serial, package, db_name)?;
        let file = format!("/data/data/{package}/databases/{db_name}");
        let cmd = format!("if run-as {package} test -f databases/{db_name} 2>/dev/null; then exec run-as {package} sqlite3 -batch -bail 'file:databases/{db_name}?mode=rw'; elif test -f {file}; then exec sqlite3 -batch -bail 'file:{file}?mode=rw'; else echo 'Cannot access {file}' >&2; exit 1; fi");
        let out = runner
            .run_with_input(
                &["-s", serial, "shell", "-T", &cmd],
                self.script()?.as_bytes(),
            )
            .map_err(|e| DbError::Other(e.to_string()))?;
        let last = out
            .stdout
            .lines()
            .filter_map(|line| line.strip_prefix("bh:"))
            .last();
        if out.success && last == Some("ok") {
            return Ok(());
        }
        let detail = format!(
            "{}{}",
            out.stdout
                .lines()
                .filter(|l| !l.starts_with("bh:") && *l != "2000")
                .collect::<Vec<_>>()
                .join("\n"),
            out.stderr
        );
        let step = last
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|i| self.steps.get(i));
        if let Some((label, _)) = step {
            if detail.contains("constraint failed")
                || detail.contains("no such table")
                || detail.contains("no such column")
            {
                return Err(DbError::Other(format!("Conflict on {label}. Device data, schema or constraints differ. No changes applied.\n{}",detail.trim())));
            }
        }
        Err(DbError::Other(format!(
            "Could not verify changes on {serial}. Check the database before retrying.\n{}",
            detail.trim()
        )))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use bh_device::FakeRunner;

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE orders (id INTEGER PRIMARY KEY, status TEXT COLLATE NOCASE, note TEXT, total REAL); INSERT INTO orders VALUES(1,'Paid',NULL,11.5),(2,'New','second',20);").unwrap();
        db
    }

    fn status(db: &Connection, id: i64) -> String {
        db.query_row("SELECT status FROM orders WHERE id=?1", [id], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn agent_preview_is_isolated_and_enforces_the_original_values_on_apply() {
        let mut local = db();
        for invalid in [
            "DROP TABLE orders",
            "DELETE FROM orders;SELECT 1",
            "UPDATE orders SET note='x' WHERE id=99",
        ] {
            assert!(Changes::preview(&mut local, invalid).is_err());
        }
        let changes =
            Changes::preview(&mut local, "UPDATE orders SET status='Sent' WHERE id=1;").unwrap();
        assert_eq!(changes.len(), 1);
        assert!(changes.review()[0].contains("status"));
        assert_eq!(status(&local, 1), "Paid");
        let live = db();
        live.execute_batch("UPDATE orders SET status='Held' WHERE id=1")
            .unwrap();
        assert!(live.execute_batch(&changes.script().unwrap()).is_err());
        assert_eq!(status(&live, 1), "Held");
        let clean = db();
        clean.execute_batch(&changes.script().unwrap()).unwrap();
        assert_eq!(status(&clean, 1), "Sent");
    }

    #[test]
    fn updates_only_changed_columns_and_preserves_new_rows() {
        let mut local = db();
        let live = db();
        let mut changes = Changes::default();
        changes
            .stage(
                &mut local,
                "UPDATE orders SET note='Alex''s team' WHERE status='Paid'",
            )
            .unwrap();
        live.execute_batch(
            "UPDATE orders SET total=44; INSERT INTO orders VALUES (3,'Paid',NULL,15)",
        )
        .unwrap();
        live.execute_batch(&changes.script().unwrap()).unwrap();
        let pair: (String, f64) = live
            .query_row("SELECT note,total FROM orders WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(pair, ("Alex's team".into(), 44.0));
        assert_eq!(
            live.query_row("SELECT note FROM orders WHERE id=3", [], |r| r
                .get::<_, Option<String>>(0))
                .unwrap(),
            None
        );
    }

    #[test]
    fn same_field_change_or_missing_row_rolls_back_whole_batch() {
        for other in [
            "UPDATE orders SET status='NEW' WHERE id=2",
            "DELETE FROM orders WHERE id=2",
        ] {
            let mut local = db();
            let live = db();
            let mut edits = Changes::default();
            edits
                .stage(&mut local, "UPDATE orders SET status='Sent'")
                .unwrap();
            live.execute_batch(other).unwrap();
            assert!(live.execute_batch(&edits.script().unwrap()).is_err());
            assert!(live.is_autocommit());
            assert_eq!(status(&live, 1), "Paid");
            assert_eq!(status(&local, 1), "Sent");
        }
    }

    #[test]
    fn deletes_require_an_unchanged_row_and_inserts_never_replace() {
        let mut local = db();
        let mut changes = Changes::default();
        changes
            .stage(&mut local, "DELETE FROM orders WHERE id=2")
            .unwrap();
        changes
            .stage(&mut local, "INSERT INTO orders VALUES (9,'Draft',NULL,3)")
            .unwrap();
        let live = db();
        live.execute_batch("UPDATE orders SET note='changed' WHERE id=2")
            .unwrap();
        assert!(live.execute_batch(&changes.script().unwrap()).is_err());
        assert_eq!(status(&live, 2), "New");
        let other = db();
        other
            .execute_batch("INSERT INTO orders VALUES(9,'Live',NULL,4)")
            .unwrap();
        assert!(other.execute_batch(&changes.script().unwrap()).is_err());
        assert_eq!(status(&other, 9), "Live");
        let clean = db();
        clean.execute_batch(&changes.script().unwrap()).unwrap();
        assert_eq!(status(&clean, 9), "Draft");
    }

    #[test]
    fn streams_to_only_the_requested_app_and_never_restarts_it() {
        let mut changes = Changes::default();
        changes
            .stage(&mut db(), "UPDATE orders SET status='private' WHERE id=1")
            .unwrap();
        let runner = FakeRunner::new();
        runner.enqueue_ok("bh:ok");
        changes
            .apply(&runner, "emulator-5554", "com.shop", "app.db")
            .unwrap();
        let calls = runner.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        let cmd = calls[0].join(" ");
        assert!(
            cmd.contains("-s emulator-5554 shell -T") && cmd.contains("/com.shop/databases/app.db")
        );
        for forbidden in [
            "force-stop",
            "push",
            "monkey",
            "private",
            "-wal",
            "-shm",
            "am start",
        ] {
            assert!(!cmd.contains(forbidden));
        }
    }

    #[test]
    fn rejects_extra_writes_from_live_cascades_and_schema_drift() {
        let mut edits = Changes::default();
        edits
            .stage(&mut db(), "DELETE FROM orders WHERE id=1")
            .unwrap();
        let live = db();
        live.execute_batch("CREATE TABLE child(order_id INTEGER REFERENCES orders(id) ON DELETE CASCADE); INSERT INTO child VALUES(1);").unwrap();
        assert!(live.execute_batch(&edits.script().unwrap()).is_err());
        assert_eq!(status(&live, 1), "Paid");
        let changed = db();
        changed
            .execute_batch("ALTER TABLE orders ADD COLUMN discount REAL")
            .unwrap();
        assert!(changed.execute_batch(&edits.script().unwrap()).is_err());
        assert_eq!(status(&changed, 1), "Paid");
    }

    #[test]
    fn supports_local_schema_experiments_without_sending_them() {
        let mut local = db();
        let mut edits = Changes::default();
        edits
            .stage(&mut local, "ALTER TABLE orders ADD COLUMN extra TEXT")
            .unwrap();
        assert!(edits.local_only());
        assert!(edits.script().is_err());
        assert!(local.prepare("SELECT extra FROM orders").is_ok());
    }

    #[test]
    fn rejects_invalid_destinations_and_reports_raw_device_errors_without_consuming_edits() {
        let mut edits = Changes::default();
        edits
            .stage(&mut db(), "UPDATE orders SET status='Held' WHERE id=1")
            .unwrap();
        let runner = FakeRunner::new();
        for (serial, package, name) in [
            ("-s ;", "com.x", "test.db"),
            ("emu", "com.x; rm", "test.db"),
            ("emu", "com.x", "../test.db"),
        ] {
            assert!(edits.apply(&runner, serial, package, name).is_err());
        }
        assert!(runner.calls.lock().unwrap().is_empty());
        runner.enqueue_fail("sqlite3: permission denied");
        let err = edits.apply(&runner, "emu", "com.x", "test.db").unwrap_err();
        assert!(err.to_string().contains("sqlite3: permission denied"));
        runner.enqueue_ok("bh:0");
        assert!(edits.apply(&runner, "emu", "com.x", "test.db").is_err());
        assert_eq!(edits.len(), 1);
    }

    #[test]
    fn streams_typed_data_as_sql_literals_without_cli_commands() {
        let mut edits = Changes::default();
        let mut local = db();
        let live = db();
        let note = "O'Brien\n.quit\n$HOME";
        edits
            .stage(
                &mut local,
                "UPDATE orders SET note='O''Brien\n.quit\n$HOME', total=2.125 WHERE id=1",
            )
            .unwrap();
        edits
            .stage(&mut local, "UPDATE orders SET status='Sent' WHERE id=1")
            .unwrap();
        let script = edits.script().unwrap();
        assert!(!script.contains(".quit"));
        live.execute_batch(&script).unwrap();
        let result: (String, f64) = live
            .query_row("SELECT note,total FROM orders WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(result, (note.into(), 2.125));
        assert_eq!(status(&live, 1), "Sent");
    }
}
