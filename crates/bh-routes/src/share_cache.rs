use bh_core::share::{manifest_to_bytes, parse_manifest, Held, ShareEndpoint, MANIFEST_BODY_CAP};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};

const FILE: &str = "share-cache.json";
const VERSION: u64 = 2;
const FILE_CAP: u64 = (MANIFEST_BODY_CAP as u64) * 2;
const OFFSET_REFRESH_MS: i64 = 5_000;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    version: u64,
    link_hash: String,
    share_id: String,
    offset_ms: i64,
    fetched_at_ms: i64,
    manifest: serde_json::Value,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Loaded {
    Absent,
    Discarded,
    Expired,
    Held(Held),
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

pub fn link_hash(endpoint: &ShareEndpoint) -> String {
    let digest = Sha256::digest(endpoint.root_url().as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn remove(dir: &Path) {
    let _ = std::fs::remove_file(path(dir));
    let _ = std::fs::remove_file(path(dir).with_extension("json.tmp"));
}

pub fn should_store(previous: Option<&Held>, next: &Held) -> bool {
    match previous {
        None => true,
        Some(old) => {
            old.manifest != next.manifest || (old.offset_ms - next.offset_ms).abs() >= OFFSET_REFRESH_MS
        }
    }
}

pub fn store(dir: &Path, endpoint: &ShareEndpoint, held: &Held, now_ms: i64) {
    let manifest: serde_json::Value =
        serde_json::from_slice(&manifest_to_bytes(&held.manifest)).unwrap_or_default();
    let entry = Entry {
        version: VERSION,
        link_hash: link_hash(endpoint),
        share_id: held.manifest.share_id.clone(),
        offset_ms: held.offset_ms,
        fetched_at_ms: now_ms,
        manifest,
    };
    let Ok(bytes) = serde_json::to_vec(&entry) else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let target = path(dir);
    let temp = target.with_extension("json.tmp");
    let written = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&temp, &target)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
}

pub fn load(dir: &Path, endpoint: &ShareEndpoint, now_ms: i64) -> Loaded {
    let target = path(dir);
    let size = match std::fs::metadata(&target) {
        Ok(meta) => meta.len(),
        Err(_) => return Loaded::Absent,
    };
    let discard = || {
        remove(dir);
        Loaded::Discarded
    };
    if size > FILE_CAP {
        return discard();
    }
    let Some(entry) = std::fs::read(&target)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Entry>(&bytes).ok())
    else {
        return discard();
    };
    if entry.version != VERSION || entry.link_hash != link_hash(endpoint) {
        return discard();
    }
    let Ok(body) = serde_json::to_vec(&entry.manifest) else {
        return discard();
    };
    let Ok(manifest) = parse_manifest(&body) else {
        return discard();
    };
    if manifest.share_id != entry.share_id {
        return discard();
    }
    let held = Held {
        manifest,
        offset_ms: entry.offset_ms,
    };
    if held.expired_at(now_ms) {
        remove(dir);
        return Loaded::Expired;
    }
    Loaded::Held(held)
}
