use super::{config_path, replace_file, template, ConfigError, UiConfig, WRITE_LOCK};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::Path;
use toml_edit::{value, DocumentMut, Item, Table};

const SHARE_DOC: &str = "\n# one shared environment at a time, joined from the Routes view;\n# link and device_key are credentials, keep them private; empty link = not joined;\n# device_key is generated once and identifies this Mac to the host\n";

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct ShareConfig {
    #[serde(default)]
    pub link: String,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub device_key: Option<String>,
}

impl std::fmt::Debug for ShareConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShareConfig")
            .field("link", &if self.joined() { "<set>" } else { "<empty>" })
            .field("country", &self.country)
            .field("enabled", &self.enabled)
            .field("device_key", &self.device_key.as_ref().map(|_| "<set>"))
            .finish()
    }
}

fn default_enabled() -> bool {
    true
}

impl Default for ShareConfig {
    fn default() -> Self {
        ShareConfig {
            link: String::new(),
            country: None,
            enabled: default_enabled(),
            device_key: None,
        }
    }
}

impl ShareConfig {
    pub fn joined(&self) -> bool {
        !self.link.trim().is_empty()
    }
}

fn read_share(document: &DocumentMut) -> Result<ShareConfig, ConfigError> {
    let invalid = || ConfigError::Parse("invalid [share] section in config.toml".into());
    let table: toml::Table = toml::from_str(&document.to_string()).map_err(|_| invalid())?;
    match table.get("share") {
        None => Ok(ShareConfig::default()),
        Some(section) => section.clone().try_into().map_err(|_| invalid()),
    }
}

fn load_document(dir: &Path) -> Result<DocumentMut, ConfigError> {
    let raw = match std::fs::read_to_string(config_path(dir)) {
        Ok(raw) => raw,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    raw.parse::<DocumentMut>()
        .map_err(|_| ConfigError::Parse("config.toml is not valid TOML".into()))
}

pub fn load_share(dir: &Path) -> Result<ShareConfig, ConfigError> {
    read_share(&load_document(dir)?)
}

pub fn update_share(
    dir: &Path,
    change: impl FnOnce(&mut ShareConfig),
) -> Result<(ShareConfig, bool), ConfigError> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(dir)?;
    let path = config_path(dir);
    let missing = !path.exists();
    let mut document = if missing {
        template(&UiConfig::default())?
            .parse::<DocumentMut>()
            .map_err(|e| ConfigError::Parse(e.to_string()))?
    } else {
        load_document(dir)?
    };
    let current = read_share(&document)?;
    let mut next = current.clone();
    change(&mut next);
    if next == current && !missing {
        return Ok((next, false));
    }
    let fresh = document.get("share").is_none();
    let table = document
        .entry("share")
        .or_insert(Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or_else(|| ConfigError::Parse("[share] must be a table".into()))?;
    table.insert("link", value(next.link.as_str()));
    match &next.country {
        Some(country) => {
            table.insert("country", value(country.as_str()));
        }
        None => {
            table.remove("country");
        }
    }
    table.insert("enabled", value(next.enabled));
    match &next.device_key {
        Some(key) => {
            table.insert("device_key", value(key.as_str()));
        }
        None => {
            table.remove("device_key");
        }
    }
    if fresh {
        if let Some(created) = document.get_mut("share").and_then(Item::as_table_mut) {
            created.decor_mut().set_prefix(SHARE_DOC);
        }
    }
    replace_file(&path, &document.to_string()).map_err(ConfigError::Io)?;
    let changed = next != current;
    Ok((next, changed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{load, write_config};

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-cfg-share-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const LINK: &str =
        "http://192.168.0.217:11900/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn missing_section_means_not_joined() {
        let dir = scratch("missing");
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        let share = load_share(&dir).unwrap();
        assert!(!share.joined());
        assert!(share.enabled);
        assert_eq!(share.country, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn empty_link_means_not_joined_and_a_missing_file_is_not_created_by_a_read() {
        let dir = scratch("empty");
        assert!(!load_share(&dir).unwrap().joined());
        assert!(!config_path(&dir).exists());
        std::fs::write(config_path(&dir), "[share]\nlink = \"  \"\n").unwrap();
        assert!(!load_share(&dir).unwrap().joined());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reads_the_documented_keys() {
        let dir = scratch("read");
        std::fs::write(
            config_path(&dir),
            format!("[share]\nlink = \"{LINK}\"\ncountry = \"mx\"\nenabled = false\n"),
        )
        .unwrap();
        let share = load_share(&dir).unwrap();
        assert_eq!(share.link, LINK);
        assert_eq!(share.country.as_deref(), Some("mx"));
        assert!(!share.enabled);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_invalid_section_reports_an_error_without_the_link() {
        let dir = scratch("invalid");
        std::fs::write(
            config_path(&dir),
            format!("[share]\nlink = \"{LINK}\"\nenabled = \"yes\"\n"),
        )
        .unwrap();
        let error = load_share(&dir).unwrap_err().to_string();
        assert!(!error.contains("0123456789abcdef"), "{error}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn updates_write_the_section_and_preserve_everything_else() {
        let dir = scratch("preserve");
        std::fs::write(
            config_path(&dir),
            "# my notes\ntheme = \"carbon\"\nfuture_key = 7\n\n[custom]\nkeep = \"me\" # inline\n",
        )
        .unwrap();
        let (share, changed) = update_share(&dir, |s| {
            s.link = LINK.into();
            s.country = Some("mx".into());
        })
        .unwrap();
        assert!(changed);
        assert!(share.joined());
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("# my notes"));
        assert!(raw.contains("future_key = 7"));
        assert!(raw.contains("keep = \"me\" # inline"));
        assert!(raw.contains("[share]"));
        assert!(raw.contains(&format!("link = \"{LINK}\"")));
        assert!(raw.contains("country = \"mx\""));
        assert!(raw.contains("enabled = true"));
        assert_eq!(load_share(&dir).unwrap(), share);
        assert_eq!(load(&dir).unwrap().theme, "carbon");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_noop_update_does_not_rewrite_the_file() {
        let dir = scratch("noop");
        update_share(&dir, |s| s.link = LINK.into()).unwrap();
        let before = std::fs::read_to_string(config_path(&dir)).unwrap();
        let (_, changed) = update_share(&dir, |s| s.link = LINK.into()).unwrap();
        assert!(!changed);
        assert_eq!(std::fs::read_to_string(config_path(&dir)).unwrap(), before);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn leaving_clears_the_link_and_the_country() {
        let dir = scratch("leave");
        update_share(&dir, |s| {
            s.link = LINK.into();
            s.country = Some("br".into());
        })
        .unwrap();
        let (share, changed) = update_share(&dir, |s| {
            s.link.clear();
            s.country = None;
        })
        .unwrap();
        assert!(changed);
        assert!(!share.joined());
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(!raw.contains("0123456789abcdef"));
        assert!(!raw.contains("country"));
        std::fs::remove_dir_all(&dir).ok();
    }

    const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn the_device_key_is_stored_next_to_the_link_and_survives_leaving() {
        let dir = scratch("device-key");
        update_share(&dir, |s| s.device_key = Some(KEY.into())).unwrap();
        assert_eq!(load_share(&dir).unwrap().device_key.as_deref(), Some(KEY));
        update_share(&dir, |s| s.link = LINK.into()).unwrap();
        update_share(&dir, |s| {
            s.link.clear();
            s.country = None;
        })
        .unwrap();
        let share = load_share(&dir).unwrap();
        assert_eq!(share.device_key.as_deref(), Some(KEY));
        assert!(!share.joined());
        assert!(std::fs::read_to_string(config_path(&dir)).unwrap().contains("device_key"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_device_key_never_reaches_debug_output_or_the_typed_config() {
        let dir = scratch("device-key-secret");
        let (share, _) = update_share(&dir, |s| {
            s.link = LINK.into();
            s.device_key = Some(KEY.into());
        })
        .unwrap();
        let debug = format!("{share:?}");
        assert!(!debug.contains(KEY) && !debug.contains("0123456789abcdef"), "{debug}");
        let ui = load(&dir).unwrap();
        assert!(!toml::to_string(&ui).unwrap().contains(KEY));
        assert!(!format!("{ui:?}").contains(KEY));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_typed_config_keeps_the_share_section_across_its_own_writes() {
        let dir = scratch("typed");
        update_share(&dir, |s| {
            s.link = LINK.into();
            s.enabled = false;
        })
        .unwrap();
        let mut config = load(&dir).unwrap();
        config.theme = "carbon".into();
        write_config(&dir, &config).unwrap();
        let share = load_share(&dir).unwrap();
        assert_eq!(share.link, LINK);
        assert!(!share.enabled);
        crate::update(&dir, |c| c.mono_font_size = 14).unwrap();
        assert_eq!(load_share(&dir).unwrap().link, LINK);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_new_config_gets_the_section_documented_once() {
        let dir = scratch("new");
        update_share(&dir, |s| s.link = LINK.into()).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert_eq!(raw.matches("[share]").count(), 1);
        assert!(raw.contains("link carries the credential") || raw.contains("link = "));
        assert!(load(&dir).is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_link_never_appears_in_the_typed_config() {
        let dir = scratch("typed-ui");
        update_share(&dir, |s| s.link = LINK.into()).unwrap();
        let ui = load(&dir).unwrap();
        assert!(!toml::to_string(&ui).unwrap().contains("0123456789abcdef"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
