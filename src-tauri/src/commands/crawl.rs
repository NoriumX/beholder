use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::Path;
use tauri_plugin_dialog::DialogExt;

const MIB: usize = 1024 * 1024;

#[derive(Serialize)]
pub struct CrawlFiles {
    document: Value,
    images: BTreeMap<String, String>,
}

fn read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err("Choose a regular file within the import size limit".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err("File exceeded the import size limit".into());
    }
    Ok(bytes)
}

fn capture(root: &Path, name: &str, limit: usize) -> Option<Vec<u8>> {
    let mut parts = name.split('/');
    let folder = parts.next()?;
    if !matches!(folder, "screens" | "sweep")
        || !name.ends_with(".png")
        || name.contains(['\\', ':'])
    {
        return None;
    }
    let mut path = root.join(folder);
    for part in parts {
        if matches!(part, "" | ".." | ".") || !fs::symlink_metadata(&path).ok()?.is_dir() {
            return None;
        }
        path.push(part);
    }
    let bytes = read(&path, limit.min(8 * MIB)).ok()?;
    bytes.starts_with(b"\x89PNG\r\n\x1a\n").then_some(bytes)
}

fn load(path: &Path) -> Result<CrawlFiles, String> {
    let root = path.parent().ok_or("Choose crawl.json")?;
    let document: Value = serde_json::from_slice(&read(path, 16 * MIB)?)
        .map_err(|e| format!("Invalid crawl JSON: {e}"))?;
    let screens = document["screens"]
        .as_array()
        .ok_or("Missing crawl screens")?;
    let shots = screens
        .iter()
        .filter_map(|s| s["captures"].as_object())
        .flat_map(|c| c.values());
    let evidence = document["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| &f["after"]);
    let mut images = BTreeMap::new();
    let mut remaining = 32 * MIB;
    for name in shots.chain(evidence).filter_map(Value::as_str).take(4096) {
        if images.contains_key(name) || name.len() > 512 {
            continue;
        }
        if let Some(png) = capture(root, name, remaining) {
            remaining -= png.len();
            images.insert(
                name.to_owned(),
                format!("data:image/png;base64,{}", STANDARD.encode(png)),
            );
        }
    }
    Ok(CrawlFiles { document, images })
}

#[tauri::command]
pub async fn screenmap_import_crawl(app: tauri::AppHandle) -> Result<Option<CrawlFiles>, String> {
    tokio::task::spawn_blocking(move || {
        let chosen = app
            .dialog()
            .file()
            .set_title("Import apksim crawl.json")
            .add_filter("Crawl JSON", &["json"])
            .blocking_pick_file();
        chosen
            .map(|p| load(&p.into_path().map_err(|e| e.to_string())?))
            .transpose()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_imports_referenced_local_png_files() {
        let dir = std::env::temp_dir().join(format!(
            "beholder-crawl-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("screens/a")).unwrap();
        fs::create_dir(dir.join("sweep")).unwrap();
        let png = b"\x89PNG\r\n\x1a\n";
        fs::write(dir.join("screens/a/one.png"), png).unwrap();
        fs::write(dir.join("sweep/two.png"), png).unwrap();
        fs::write(dir.join("screens/not.png"), b"<svg/>").unwrap();
        let path = dir.join("crawl.json");
        fs::write(&path, r#"{"screens":[{"captures":{"phone":"screens/a/one.png","other":"screens/missing.png"}}],"findings":[{"after":"sweep/two.png"}]}"#).unwrap();
        let files = load(&path).unwrap();
        assert_eq!(files.images.len(), 2);
        assert!(files.images["screens/a/one.png"].starts_with("data:image/png;base64,"));
        assert!(files.images.contains_key("sweep/two.png"));
        for name in [
            "screens/not.png",
            "screens/../sweep/two.png",
            "file:///sweep/two.png",
            "/sweep/two.png",
            "screens/..\\sweep/two.png",
        ] {
            assert!(capture(&dir, name, 100).is_none());
        }
        assert!(capture(&dir, "sweep/two.png", 7).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("sweep"), dir.join("screens/link")).unwrap();
            assert!(capture(&dir, "screens/link/two.png", 100).is_none());
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
