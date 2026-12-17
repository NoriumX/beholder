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
pub struct EditSessions(Arc<Mutex<HashMap<Target, Session>>>);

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

#[tauri::command]
pub async fn apply_db_to_device(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    serial: String,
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
    use super::write_query_text;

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
