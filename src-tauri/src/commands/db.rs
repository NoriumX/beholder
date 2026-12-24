use crate::state::AppState;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use tauri::{Manager, State};

type Target = (String, String, String);
type Session = Arc<Mutex<Option<(u64, bh_db::Changes)>>>;

#[derive(Clone, Default)]
pub struct EditSessions(
    Arc<Mutex<HashMap<Target, Session>>>,
    Arc<Mutex<HashMap<Target, Review>>>,
);

struct Review {
    id: String,
    revision: u64,
    created: std::time::Instant,
    changes: bh_db::Changes,
}

impl Review {
    fn fresh(&self) -> bool {
        self.created.elapsed() < std::time::Duration::from_secs(300)
    }
}

impl EditSessions {
    fn session(&self, serial: &str, package: &str, db: &str) -> Result<Session, String> {
        let key = (serial.to_owned(), package.to_owned(), db.to_owned());
        Ok(self
            .0
            .lock()
            .map_err(|_| STALE)?
            .entry(key)
            .or_default()
            .clone())
    }

    pub(super) fn preview(
        &self,
        store: &bh_agent::AgentStore,
        target: Target,
        sql: &str,
    ) -> Result<serde_json::Value, String> {
        let (serial, package, name) = &target;
        let session = self.session(serial, package, name)?;
        let mut current = session.lock().map_err(|_| STALE)?;
        let path = store
            .database_path(serial, package, name)
            .ok_or("Pull the database before previewing changes.")?;
        let (revision, edits) =
            current.get_or_insert_with(|| (next_revision(), Default::default()));
        if !edits.is_empty() || edits.local_only() {
            return Err("Review pending edits in Databases before previewing changes.".into());
        }
        let mut conn =
            bh_db::open_snapshot_rw(std::path::Path::new(&path)).map_err(|e| e.to_string())?;
        let changes = bh_db::Changes::preview(&mut conn, sql).map_err(|e| e.to_string())?;
        let id = bh_agent::generate_token();
        let response = serde_json::json!({
            "serial":serial,"pkg":package,"db":name,"review_id":id,"expires_in_seconds":300,
            "changes":changes.len(),"operations":changes.review(),"truncated":changes.len()>50
        });
        let mut pending = self.1.lock().map_err(|_| STALE)?;
        pending.retain(|_, review| review.fresh());
        if pending.len() >= 8 && !pending.contains_key(&target) {
            return Err(
                "Too many pending database previews. Finish one or wait for expiry.".into(),
            );
        }
        pending.insert(
            target,
            Review {
                id,
                revision: *revision,
                changes,
                created: std::time::Instant::now(),
            },
        );
        Ok(response)
    }

    pub(super) fn apply_review(
        &self,
        store: &bh_agent::AgentStore,
        runner: &dyn bh_device::CommandRunner,
        target: Target,
        id: &str,
    ) -> Result<usize, String> {
        let (serial, package, name) = &target;
        let session = self.session(serial, package, name)?;
        let mut current = session.lock().map_err(|_| STALE)?;
        let (revision, edits) = current.as_ref().ok_or(STALE)?;
        let review = {
            let mut pending = self.1.lock().map_err(|_| STALE)?;
            let entry = pending.get(&target).ok_or(STALE)?;
            if entry.id != id
                || !entry.fresh()
                || entry.revision != *revision
                || !edits.is_empty()
                || edits.local_only()
            {
                return Err("Review expired or the snapshot changed. Preview again.".into());
            }
            pending.remove(&target).ok_or(STALE)?
        };
        review
            .changes
            .apply(runner, serial, package, name)
            .map_err(|e| e.to_string())?;
        *current = None;
        store.unregister_database(serial, package, name);
        Ok(review.changes.len())
    }

    pub fn agent_pull<T>(
        &self,
        serial: &str,
        package: &str,
        db: &str,
        pull: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let session = self.session(serial, package, db)?;
        let mut edits = session.lock().map_err(|_| STALE)?;
        if edits
            .as_ref()
            .is_some_and(|(_, changes)| !changes.is_empty() || changes.local_only())
        {
            return Err("This snapshot has unapplied changes in Databases.".into());
        }
        let info = pull()?;
        *edits = None;
        Ok(info)
    }
}

#[derive(serde::Serialize)]
pub struct Versioned<T> {
    #[serde(flatten)]
    value: T,
    revision: u64,
    local_only: bool,
}

fn next_revision() -> u64 {
    static ID: AtomicU64 = AtomicU64::new(1);
    ID.fetch_add(1, Ordering::Relaxed)
}

const STALE: &str = "This database session has changed. Refresh the snapshot before editing.";

fn snapshot_root(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("db-snapshots"))
}

fn existing_snapshot_path(
    app: &tauri::AppHandle,
    serial: &str,
    package: &str,
    db_name: &str,
) -> Result<std::path::PathBuf, String> {
    let root = snapshot_root(app)?;
    let dir = bh_db::snapshot_dir(&root, serial, package, db_name).map_err(|e| e.to_string())?;
    let path = dir.join(db_name);
    if !path.is_file() {
        return Err(format!(
            "no local snapshot of {db_name} yet; press Refresh to pull one first"
        ));
    }
    Ok(path)
}

#[tauri::command]
pub async fn list_app_databases(
    state: State<'_, AppState>,
    serial: String,
    package: String,
) -> Result<Vec<bh_db::DbFile>, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        bh_db::list_databases(runner.as_ref(), &serial, &package).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn pull_database_snapshot(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: String,
    package: String,
    db_name: String,
) -> Result<Versioned<bh_db::SnapshotInfo>, String> {
    let session = app
        .state::<EditSessions>()
        .session(&serial, &package, &db_name)?;
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let root = snapshot_root(&app)?;
    let pull_serial = serial.clone();
    let pull_package = package.clone();
    let pull_db = db_name.clone();
    let info = tokio::task::spawn_blocking(move || {
        let mut edits = session.lock().map_err(|_| STALE)?;
        let value = bh_db::pull_snapshot(
            runner.as_ref(),
            &pull_serial,
            &pull_package,
            &pull_db,
            &root,
        )
        .map_err(|e| e.to_string())?;
        let revision = next_revision();
        *edits = Some((revision, bh_db::Changes::default()));
        Ok::<_, String>(Versioned {
            value,
            revision,
            local_only: false,
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some(agent) = app.try_state::<crate::state::AgentState>() {
        agent
            .store
            .register_database(&serial, &package, &db_name, &info.value.local_path);
    }
    Ok(info)
}

#[tauri::command]
pub async fn delete_snapshot(
    app: tauri::AppHandle,
    serial: String,
    package: String,
    db_name: String,
) -> Result<bool, String> {
    let root = snapshot_root(&app)?;
    if let Some(agent) = app.try_state::<crate::state::AgentState>() {
        agent.store.unregister_database(&serial, &package, &db_name);
    }
    let session = app
        .state::<EditSessions>()
        .session(&serial, &package, &db_name)?;
    tokio::task::spawn_blocking(move || {
        let mut edits = session.lock().map_err(|_| STALE)?;
        let deleted = bh_db::delete_snapshot(&serial, &package, &db_name, &root)
            .map_err(|e| e.to_string())?;
        *edits = None;
        Ok(deleted)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn database_tables(
    app: tauri::AppHandle,
    serial: String,
    package: String,
    db_name: String,
) -> Result<Vec<bh_db::TableSummary>, String> {
    let path = existing_snapshot_path(&app, &serial, &package, &db_name)?;
    tokio::task::spawn_blocking(move || -> Result<Vec<bh_db::TableSummary>, String> {
        let conn = bh_db::open_snapshot(&path).map_err(|e| e.to_string())?;
        bh_db::tables(&conn).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn database_schema(
    app: tauri::AppHandle,
    serial: String,
    package: String,
    db_name: String,
) -> Result<Vec<bh_db::TableSchema>, String> {
    let path = existing_snapshot_path(&app, &serial, &package, &db_name)?;
    tokio::task::spawn_blocking(move || -> Result<Vec<bh_db::TableSchema>, String> {
        let conn = bh_db::open_snapshot(&path).map_err(|e| e.to_string())?;
        bh_db::schema(&conn).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn database_table_rows(
    app: tauri::AppHandle,
    serial: String,
    package: String,
    db_name: String,
    table: String,
    page: i64,
    page_size: i64,
    search: Option<String>,
    order_by: Option<String>,
    order_dir: Option<String>,
) -> Result<bh_db::TablePage, String> {
    let limit = page_size.clamp(1, 500);
    let offset = page.max(0).saturating_mul(limit);
    let dir = match order_dir.as_deref() {
        None => None,
        Some("asc") => Some(bh_db::OrderDir::Asc),
        Some("desc") => Some(bh_db::OrderDir::Desc),
        Some(other) => {
            return Err(format!(
                "invalid order_dir '{other}': expected 'asc' or 'desc'"
            ))
        }
    };
    let path = existing_snapshot_path(&app, &serial, &package, &db_name)?;
    tokio::task::spawn_blocking(move || -> Result<bh_db::TablePage, String> {
        let conn = bh_db::open_snapshot(&path).map_err(|e| e.to_string())?;
        bh_db::table_rows(
            &conn,
            &table,
            limit,
            offset,
            search.as_deref(),
            order_by.as_deref(),
            dir,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn run_db_query(
    app: tauri::AppHandle,
    serial: String,
    package: String,
    db_name: String,
    sql: String,
) -> Result<bh_db::QueryResult, String> {
    let path = existing_snapshot_path(&app, &serial, &package, &db_name)?;
    tokio::task::spawn_blocking(move || -> Result<bh_db::QueryResult, String> {
        let conn = bh_db::open_snapshot(&path).map_err(|e| e.to_string())?;
        bh_db::run_query(&conn, &sql).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn run_db_mutation(
    app: tauri::AppHandle,
    serial: String,
    package: String,
    db_name: String,
    sql: String,
    revision: u64,
) -> Result<Versioned<bh_db::MutationResult>, String> {
    let path = existing_snapshot_path(&app, &serial, &package, &db_name)?;
    let session = app
        .state::<EditSessions>()
        .session(&serial, &package, &db_name)?;
    tokio::task::spawn_blocking(move || {
        let mut edits = session.lock().map_err(|_| STALE)?;
        let (current, changes) = edits.as_mut().ok_or(STALE)?;
        if *current != revision {
            return Err(STALE.to_string());
        }
        let mut conn = bh_db::open_snapshot_rw(&path).map_err(|e| e.to_string())?;
        let value = changes.stage(&mut conn, &sql).map_err(|e| e.to_string())?;
        if value.changes > 0 || changes.local_only() {
            *current = next_revision();
        }
        Ok(Versioned {
            value,
            revision: *current,
            local_only: changes.local_only(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn confirm_avd(runner: &dyn bh_device::CommandRunner, serial: &str, avd: Option<&str>) -> Result<(), String> {
    let Some(avd) = avd else { return Ok(()) };
    match super::avd_name(runner, serial) {
        Some(name) if name == avd => Ok(()),
        Some(name) => Err(format!("{serial} is now {name}, and these edits are for {avd}. Nothing was applied.")),
        None => Err(format!("Could not confirm that {serial} is still {avd}. Nothing was applied.")),
    }
}

#[tauri::command]
pub async fn apply_db_to_device(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: String,
    avd: Option<String>,
    package: String,
    db_name: String,
    revision: u64,
) -> Result<(), String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    let session = app
        .state::<EditSessions>()
        .session(&serial, &package, &db_name)?;
    tokio::task::spawn_blocking(move || {
        let mut edits = session.lock().map_err(|_| STALE)?;
        let (current, changes) = edits.as_ref().ok_or(STALE)?;
        if *current != revision {
            return Err(STALE.to_string());
        }
        confirm_avd(runner.as_ref(), &serial, avd.as_deref())?;
        changes
            .apply(runner.as_ref(), &serial, &package, &db_name)
            .map_err(|e| e.to_string())?;
        *edits = None;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reveal_snapshot(
    app: tauri::AppHandle,
    serial: String,
    package: String,
    db_name: String,
) -> Result<(), String> {
    let path = existing_snapshot_path(&app, &serial, &package, &db_name)?;
    tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_snapshot(
    app: tauri::AppHandle,
    serial: String,
    package: String,
    db_name: String,
    dest_path: String,
) -> Result<(), String> {
    let src = existing_snapshot_path(&app, &serial, &package, &db_name)?;
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        std::fs::copy(&src, &dest_path).map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn write_query_text(dest_path: &str, content: &str) -> Result<(), String> {
    let path = std::path::Path::new(dest_path);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.is_dir() {
            return Err(format!(
                "parent directory does not exist: {}",
                parent.display()
            ));
        }
    }
    std::fs::write(path, content).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn export_query_text(dest_path: String, content: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || write_query_text(&dest_path, &content))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::{confirm_avd, write_query_text};

    #[test]
    fn edits_only_reach_the_emulator_they_were_made_on() {
        let answers = |name: &str| {
            let runner = bh_device::FakeRunner::new();
            for _ in 0..3 {
                runner.enqueue_ok(name);
            }
            runner
        };
        assert!(confirm_avd(&answers("Pixel_9\nOK\n"), "emulator-5554", Some("Pixel_9")).is_ok());
        let moved = confirm_avd(&answers("Pixel_10\nOK\n"), "emulator-5554", Some("Pixel_9")).unwrap_err();
        assert!(moved.contains("is now Pixel_10") && moved.contains("Nothing was applied"), "{moved}");
        let silent = confirm_avd(&answers(""), "emulator-5554", Some("Pixel_9")).unwrap_err();
        assert!(silent.contains("Could not confirm"), "{silent}");
        assert!(confirm_avd(&answers(""), "R5CT91", None).is_ok());
    }

    fn query_text_temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "beholder-query-text-{}-{}",
            std::process::id(),
            tag
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_query_text_writes_content_verbatim() {
        let dir = query_text_temp_dir("verbatim");
        let dest = dir.join("out.md");
        write_query_text(
            &dest.display().to_string(),
            "| id | name |\n| --- | --- |\n| 1 | ada |\n",
        )
        .unwrap();
        let written = std::fs::read_to_string(&dest).unwrap();
        assert_eq!(written, "| id | name |\n| --- | --- |\n| 1 | ada |\n");
        let _ = std::fs::remove_file(&dest);
    }

    #[test]
    fn write_query_text_overwrites_an_existing_file() {
        let dir = query_text_temp_dir("overwrite");
        let dest = dir.join("out.md");
        std::fs::write(&dest, "old content").unwrap();
        write_query_text(&dest.display().to_string(), "new content").unwrap();
        let written = std::fs::read_to_string(&dest).unwrap();
        assert_eq!(written, "new content");
        let _ = std::fs::remove_file(&dest);
    }

    #[test]
    fn write_query_text_rejects_missing_parent_dir() {
        let dir = query_text_temp_dir("missing");
        let dest = dir.join("nope").join("out.md");
        let err = write_query_text(&dest.display().to_string(), "x").unwrap_err();
        assert!(
            err.contains("parent directory does not exist"),
            "got: {err}"
        );
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;

    #[test]
    fn review_is_bound_to_target_revision_and_single_use() {
        let sessions = EditSessions::default();
        let store = bh_agent::AgentStore::new(Default::default());
        let path = std::env::temp_dir().join(format!("review-{}.db", bh_agent::generate_token()));
        let conn = bh_db::open_snapshot(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE t(id INTEGER PRIMARY KEY, value); INSERT INTO t VALUES(1,2);",
        )
        .unwrap();
        let target = ("emu".to_string(), "demo".to_string(), "shop.db".to_string());
        let other = (
            "second".to_string(),
            "demo".to_string(),
            "shop.db".to_string(),
        );
        let runner = bh_device::FakeRunner::new();
        store.register_database("emu", "demo", "shop.db", path.to_str().unwrap());
        let preview = || {
            sessions
                .preview(&store, target.clone(), "UPDATE t SET value=9 WHERE id=1")
                .unwrap()
        };
        let initial = preview();
        let id = initial["review_id"].as_str().unwrap();
        assert!(sessions.apply_review(&store, &runner, other, id).is_err());
        assert!(sessions
            .apply_review(&store, &runner, target.clone(), "wrong")
            .is_err());
        sessions
            .agent_pull("emu", "demo", "shop.db", || Ok(()))
            .unwrap();
        assert!(sessions
            .apply_review(&store, &runner, target.clone(), id)
            .is_err());
        let fresh = preview();
        let id = fresh["review_id"].as_str().unwrap();
        runner.enqueue_ok("bh:ok");
        assert_eq!(
            sessions
                .apply_review(&store, &runner, target.clone(), id)
                .unwrap(),
            1
        );
        assert!(sessions
            .apply_review(&store, &runner, target.clone(), id)
            .is_err());
        assert_eq!(runner.calls.lock().unwrap().len(), 1);
        assert!(store.database_path("emu", "demo", "shop.db").is_none());
        assert_eq!(
            conn.query_row("SELECT value FROM t", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            2
        );
        drop(conn);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn concurrent_pulls_are_isolated_by_device_package_and_file() {
        let sessions = EditSessions::default();
        let target = sessions.session("A", "shop", "data.db").unwrap();
        *target.lock().unwrap() = Some((1, bh_db::Changes::default()));
        for (serial, pkg, file) in [
            ("B", "shop", "data.db"),
            ("A", "store", "data.db"),
            ("A", "shop", "other.db"),
        ] {
            sessions.agent_pull(serial, pkg, file, || Ok(())).unwrap();
            assert!(target.lock().unwrap().is_some());
        }
        assert!(sessions
            .agent_pull("A", "shop", "data.db", || Err::<(), _>("failed".into()))
            .is_err());
        assert!(target.lock().unwrap().is_some());
        sessions
            .agent_pull("A", "shop", "data.db", || Ok(()))
            .unwrap();
        assert!(target.lock().unwrap().is_none());
    }
}
