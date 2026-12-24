use crate::{read_existing, screens, write_atomic, SaveError, ScreenMap};
use std::path::{Path, PathBuf};

pub fn map_file(dir: &Path, app: &str) -> PathBuf {
    let name = if app.trim().is_empty() {
        "_".to_string()
    } else {
        screens::key(app)
    };
    dir.join(format!("{name}.json"))
}

pub fn load(dir: &Path, app: &str) -> Result<Option<ScreenMap>, SaveError> {
    read_existing(&map_file(dir, app))
}

pub fn store(dir: &Path, map: &ScreenMap) -> Result<(), SaveError> {
    std::fs::create_dir_all(dir).map_err(|e| SaveError::Io(dir.into(), e))?;
    write_atomic(&map_file(dir, &map.app), map)
}

pub fn list(dir: &Path) -> Vec<ScreenMap> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut maps: Vec<ScreenMap> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("json"))
        .filter_map(|path| read_existing(&path).ok().flatten())
        .collect();
    maps.sort_by(|a, b| a.app.cmp(&b.app));
    maps
}

pub fn remove(dir: &Path, app: &str) -> Result<(), SaveError> {
    let path = map_file(dir, app);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(SaveError::Io(path, e)),
    }
}
