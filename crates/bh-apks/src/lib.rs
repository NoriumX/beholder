use bh_config::ApksConfig;
use serde::Serialize;
use std::path::{Path, PathBuf};

const MAX_PAGES: usize = 100;

pub const UNCONFIGURED_ERROR: &str = "apks source is not configured";

pub fn normalize_list_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("URL is required".into());
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Ok(trimmed.to_string())
    } else {
        Err(format!(
            "apks.list_url must start with http:// or https://: {trimmed}"
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TestApksListResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct ApkMeta {
    pub version: Option<String>,
    pub env: Option<String>,
    pub build: Option<u32>,
    pub flavor: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApkEntry {
    pub name: String,
    pub url: String,
    pub version: Option<String>,
    pub env: Option<String>,
    pub build: Option<u32>,
    pub flavor: Option<String>,
    pub date: Option<String>,
    pub size_bytes: u64,
    pub last_modified: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadProgress {
    pub name: String,
    pub received: u64,
    pub total: u64,
}

pub fn parse_apk_name(name: &str) -> ApkMeta {
    let mut meta = ApkMeta::default();
    let base = name.strip_suffix(".apk").unwrap_or(name);
    let tokens: Vec<&str> = base.split('-').collect();
    let Some(bi) = tokens.iter().position(|t| t.eq_ignore_ascii_case("build")) else {
        return meta;
    };
    if bi < 1 || bi + 1 >= tokens.len() {
        return meta;
    }
    let Some(build) = tokens[bi + 1].parse::<u32>().ok() else {
        return meta;
    };
    if tokens.len() > 1 && tokens[1].len() > 1 {
        meta.version = tokens[1].strip_prefix('v').map(|s| s.to_string());
    }
    if bi >= 2 {
        let env_tok = tokens[bi - 1];
        if env_tok.eq_ignore_ascii_case("qa") || env_tok.eq_ignore_ascii_case("prod") {
            meta.env = Some(env_tok.to_ascii_uppercase());
        }
    }
    meta.build = Some(build);
    let after = &tokens[bi + 2..];
    if let Some(ri) = after.iter().position(|t| t.eq_ignore_ascii_case("rn")) {
        if ri > 0 {
            meta.flavor = Some(after[..ri].join("-"));
        }
        if after.len() > ri + 2 && after[ri + 1].eq_ignore_ascii_case("from") {
            meta.date = Some(after[ri + 2..].join("-"));
        }
    }
    meta
}

struct BlobRaw {
    name: String,
    url: String,
    last_modified: String,
    content_length: u64,
}

fn xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml_unescape(&xml[start..end]))
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn parse_listing(xml: &str) -> Vec<BlobRaw> {
    let mut out = vec![];
    let mut rest = xml;
    while let Some(start) = rest.find("<Blob>") {
        let after = &rest[start + "<Blob>".len()..];
        let Some(end) = after.find("</Blob>") else {
            break;
        };
        let block = &after[..end];
        out.push(BlobRaw {
            name: xml_tag(block, "Name").unwrap_or_default(),
            url: xml_tag(block, "Url").unwrap_or_default(),
            last_modified: xml_tag(block, "Last-Modified").unwrap_or_default(),
            content_length: xml_tag(block, "Content-Length")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
        });
        rest = &after[end + "</Blob>".len()..];
    }
    out
}

fn rfc1123_key(s: &str) -> (i32, u32, u32, u32, u32, u32) {
    let rest = s.split_once(", ").map(|(_, r)| r).unwrap_or(s);
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() < 4 {
        return (0, 0, 0, 0, 0, 0);
    }
    let month = match parts[1] {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => 0,
    };
    let time: Vec<u32> = parts[3].split(':').map(|p| p.parse().unwrap_or(0)).collect();
    let t = |i: usize| time.get(i).copied().unwrap_or(0);
    (
        parts[2].parse().unwrap_or(0),
        month,
        parts[0].parse().unwrap_or(0),
        t(0),
        t(1),
        t(2),
    )
}

async fn fetch_listing_page(
    client: &reqwest::Client,
    url: reqwest::Url,
) -> Result<String, String> {
    client
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())
}

pub async fn count_listed_apks(list_url: &str) -> TestApksListResult {
    let normalized = match normalize_list_url(list_url) {
        Ok(url) => url,
        Err(e) => {
            return TestApksListResult {
                ok: false,
                count: None,
                error: Some(e),
            }
        }
    };
    let url = match reqwest::Url::parse(&normalized) {
        Ok(url) => url,
        Err(e) => {
            return TestApksListResult {
                ok: false,
                count: None,
                error: Some(e.to_string()),
            }
        }
    };
    let client = reqwest::Client::new();
    match fetch_listing_page(&client, url).await {
        Ok(body) => TestApksListResult {
            ok: true,
            count: Some(parse_listing(&body).len()),
            error: None,
        },
        Err(e) => TestApksListResult {
            ok: false,
            count: None,
            error: Some(e),
        },
    }
}

pub async fn list_apks(list_url: &str) -> Result<Vec<ApkEntry>, String> {
    let list_url = normalize_list_url(list_url)?;
    let client = reqwest::Client::new();
    let mut raw = vec![];
    let mut marker: Option<String> = None;
    let mut prev_marker: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut url = reqwest::Url::parse(&list_url).map_err(|e| e.to_string())?;
        if let Some(m) = &marker {
            url.query_pairs_mut().append_pair("marker", m);
        }
        let body = fetch_listing_page(&client, url).await?;
        raw.extend(parse_listing(&body));
        let next = xml_tag(&body, "NextMarker").filter(|s| !s.is_empty());
        if next.is_none() || next == prev_marker {
            break;
        }
        prev_marker.clone_from(&next);
        marker = next;
    }
    let mut entries: Vec<ApkEntry> = raw
        .into_iter()
        .map(|b| {
            let meta = parse_apk_name(&b.name);
            ApkEntry {
                name: b.name,
                url: b.url,
                version: meta.version,
                env: meta.env,
                build: meta.build,
                flavor: meta.flavor,
                date: meta.date,
                size_bytes: b.content_length,
                last_modified: b.last_modified,
            }
        })
        .collect();
    entries.sort_by(|a, b| {
        rfc1123_key(&b.last_modified).cmp(&rfc1123_key(&a.last_modified))
    });
    Ok(entries)
}

pub fn sanitize_file_name(name: &str) -> Result<String, String> {
    std::path::Path::new(name)
        .file_name()
        .and_then(|f| f.to_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("invalid apk file name: {name}"))
        .map(str::to_string)
}

pub fn effective_download_dir(
    home: &Path,
    default_dir: &Path,
    apks: &ApksConfig,
) -> Result<PathBuf, String> {
    let Some(raw) = apks.download_dir.as_deref() else {
        return Ok(default_dir.to_path_buf());
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(default_dir.to_path_buf());
    }
    if trimmed == "~" {
        return Ok(home.to_path_buf());
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return Ok(home.join(rest));
    }
    if trimmed.starts_with('/') {
        return Ok(PathBuf::from(trimmed));
    }
    Err(format!(
        "apks.download_dir must be an absolute path (start with / or ~): {trimmed}"
    ))
}

pub fn existing_download_for(
    dir: &Path,
    safe_name: &str,
    expected_size_bytes: Option<u64>,
) -> Result<Option<PathBuf>, String> {
    let Some(expected) = expected_size_bytes.filter(|s| *s > 0) else {
        return Ok(None);
    };
    match std::fs::metadata(dir.join(safe_name)) {
        Ok(meta) => Ok((meta.len() == expected).then(|| dir.join(safe_name))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn is_partial_download(name: &str) -> bool {
    name.ends_with(".part")
}

pub async fn download_apk(
    dir: &Path,
    url: &str,
    name: &str,
    expected_size_bytes: Option<u64>,
    mut on_progress: impl FnMut(DownloadProgress),
) -> Result<String, String> {
    let safe = sanitize_file_name(name)?;
    let dest = dir.join(&safe);
    if let Some(existing) = existing_download_for(dir, &safe, expected_size_bytes)? {
        return Ok(existing.to_string_lossy().to_string());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;

    let response = reqwest::get(url)
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let total = response.content_length().unwrap_or(0);
    let part = dir.join(format!("{safe}.part"));
    let result = write_download(response, &part, &safe, total, expected_size_bytes, &mut on_progress).await;
    match result {
        Ok(()) => {
            if let Err(e) = tokio::fs::rename(&part, &dest).await {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(e.to_string());
            }
            Ok(dest.to_string_lossy().to_string())
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(&part).await;
            Err(e)
        }
    }
}

async fn write_download(
    response: reqwest::Response,
    part: &Path,
    safe: &str,
    total: u64,
    expected_size_bytes: Option<u64>,
    on_progress: &mut impl FnMut(DownloadProgress),
) -> Result<(), String> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;

    let mut file = tokio::fs::File::create(part)
        .await
        .map_err(|e| e.to_string())?;
    let mut stream = response.bytes_stream();
    let mut received: u64 = 0;
    let mut last_emit = std::time::Instant::now();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        file.write_all(&chunk).await.map_err(|e| e.to_string())?;
        received += chunk.len() as u64;
        if last_emit.elapsed() >= std::time::Duration::from_millis(200) {
            on_progress(DownloadProgress {
                name: safe.to_string(),
                received,
                total,
            });
            last_emit = std::time::Instant::now();
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    if total > 0 && received != total {
        return Err(format!("incomplete download: received {received} of {total} bytes"));
    }
    if let Some(expected) = expected_size_bytes.filter(|s| *s > 0) {
        if received != expected {
            return Err(format!("unexpected download size: received {received}, expected {expected} bytes"));
        }
    }
    on_progress(DownloadProgress {
        name: safe.to_string(),
        received,
        total,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_blob_prefixes() {
        assert_eq!(sanitize_file_name("APKs/foo.apk").unwrap(), "foo.apk");
        assert_eq!(sanitize_file_name("contenidos/APKs/foo.apk").unwrap(), "foo.apk");
    }

    #[test]
    fn sanitize_keeps_plain_names() {
        assert_eq!(sanitize_file_name("foo.apk").unwrap(), "foo.apk");
    }

    #[test]
    fn sanitize_reduces_traversal_to_a_bare_file_name() {
        assert_eq!(sanitize_file_name("../config.toml").unwrap(), "config.toml");
        assert_eq!(sanitize_file_name("/etc/passwd").unwrap(), "passwd");
    }

    #[test]
    fn sanitize_rejects_degenerate_names() {
        for name in ["", ".", "..", "/", "//"] {
            assert_eq!(
                sanitize_file_name(name).unwrap_err(),
                format!("invalid apk file name: {name}"),
                "{name:?}"
            );
        }
    }

    #[test]
    fn sanitize_drops_trailing_slashes_like_path_file_name() {
        assert_eq!(sanitize_file_name("foo.apk/").unwrap(), "foo.apk");
        assert_eq!(sanitize_file_name("APKs/foo.apk/").unwrap(), "foo.apk");
    }

    fn apks_with_download_dir(raw: &str) -> ApksConfig {
        ApksConfig {
            download_dir: Some(raw.into()),
            ..ApksConfig::default()
        }
    }

    #[test]
    fn effective_dir_defaults_when_unset_or_blank() {
        let home = Path::new("/home/tester");
        let default_dir = Path::new("/data/beholder/apks");
        assert_eq!(
            effective_download_dir(home, default_dir, &ApksConfig::default()).unwrap(),
            PathBuf::from("/data/beholder/apks")
        );
        for raw in ["", "   "] {
            assert_eq!(
                effective_download_dir(home, default_dir, &apks_with_download_dir(raw)).unwrap(),
                PathBuf::from("/data/beholder/apks"),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn effective_dir_expands_home_relative() {
        let home = Path::new("/home/tester");
        let default_dir = Path::new("/data/beholder/apks");
        assert_eq!(
            effective_download_dir(home, default_dir, &apks_with_download_dir("~")).unwrap(),
            PathBuf::from("/home/tester")
        );
        assert_eq!(
            effective_download_dir(home, default_dir, &apks_with_download_dir("~/x")).unwrap(),
            PathBuf::from("/home/tester/x")
        );
    }

    #[test]
    fn effective_dir_passes_absolute_through_trimmed_without_canonicalization() {
        let home = Path::new("/home/tester");
        let default_dir = Path::new("/data/beholder/apks");
        let missing = std::env::temp_dir().join(format!(
            "bh-apks-no-such-dir-{}-{}",
            std::process::id(),
            "nonexistent"
        ));
        let raw = format!("  {}  ", missing.display());
        assert_eq!(
            effective_download_dir(home, default_dir, &apks_with_download_dir(&raw)).unwrap(),
            missing
        );
        assert!(!missing.exists());
    }

    #[test]
    fn effective_dir_rejects_relative_paths_naming_the_value() {
        let home = Path::new("/home/tester");
        let default_dir = Path::new("/data/beholder/apks");
        for raw in ["apks", "Downloads/apks", "~foo"] {
            assert_eq!(
                effective_download_dir(home, default_dir, &apks_with_download_dir(raw)).unwrap_err(),
                format!("apks.download_dir must be an absolute path (start with / or ~): {raw}"),
                "{raw}"
            );
        }
    }

    fn temp_apks_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bh-apks-existing-{}-{label}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn existing_download_missing_file_yields_none() {
        let dir = temp_apks_dir("missing");
        assert_eq!(
            existing_download_for(&dir, "foo.apk", Some(10)).unwrap(),
            None
        );
        let absent_dir = std::env::temp_dir().join(format!(
            "bh-apks-existing-{}-absent-dir",
            std::process::id()
        ));
        assert_eq!(
            existing_download_for(&absent_dir, "foo.apk", Some(10)).unwrap(),
            None
        );
    }

    #[test]
    fn existing_download_exact_size_match_yields_path() {
        let dir = temp_apks_dir("exact");
        std::fs::write(dir.join("foo.apk"), vec![0u8; 4]).unwrap();
        assert_eq!(
            existing_download_for(&dir, "foo.apk", Some(4)).unwrap(),
            Some(dir.join("foo.apk"))
        );
    }

    #[test]
    fn existing_download_size_mismatch_yields_none() {
        let dir = temp_apks_dir("mismatch");
        std::fs::write(dir.join("foo.apk"), vec![0u8; 3]).unwrap();
        assert_eq!(
            existing_download_for(&dir, "foo.apk", Some(4)).unwrap(),
            None
        );
    }

    #[test]
    fn existing_download_unknown_or_zero_expected_never_reuses() {
        let dir = temp_apks_dir("unknown");
        std::fs::write(dir.join("foo.apk"), vec![0u8; 4]).unwrap();
        assert_eq!(existing_download_for(&dir, "foo.apk", None).unwrap(), None);
        assert_eq!(
            existing_download_for(&dir, "foo.apk", Some(0)).unwrap(),
            None
        );
    }

    #[test]
    fn existing_download_unexpected_io_error_is_err() {
        let dir = temp_apks_dir("io-error");
        std::fs::write(dir.join("blocker"), b"x").unwrap();
        assert!(existing_download_for(&dir, "blocker/foo.apk", Some(1)).is_err());
    }

    #[test]
    fn parses_apk_filename_variants() {
        let cases = [
            (
                "shop-v1.2.14-QA-build-1214-release-RN-from-10-07-2026.apk",
                "1.2.14",
                "QA",
                1214,
                "release",
                "10-07-2026",
            ),
            (
                "shop-v0.0.0-demo-QA-build-1-release-RN-from-20-04-2026.apk",
                "0.0.0",
                "QA",
                1,
                "release",
                "20-04-2026",
            ),
            (
                "shop-v0.0.5-PROD-build-5-release-RN-from-07-07-2026.apk",
                "0.0.5",
                "PROD",
                5,
                "release",
                "07-07-2026",
            ),
            (
                "shop-v0.0.0.1-QA-build-1-automation-RN-from-17-07-2026.apk",
                "0.0.0.1",
                "QA",
                1,
                "automation",
                "17-07-2026",
            ),
            (
                "shop-v0.0.4-QA-build-4-release-RN-from-07-07-2026.apk",
                "0.0.4",
                "QA",
                4,
                "release",
                "07-07-2026",
            ),
        ];
        for (name, version, env, build, flavor, date) in cases {
            let meta = parse_apk_name(name);
            assert_eq!(meta.version.as_deref(), Some(version), "{name}");
            assert_eq!(meta.env.as_deref(), Some(env), "{name}");
            assert_eq!(meta.build, Some(build), "{name}");
            assert_eq!(meta.flavor.as_deref(), Some(flavor), "{name}");
            assert_eq!(meta.date.as_deref(), Some(date), "{name}");
        }
    }

    #[test]
    fn unparsable_name_yields_null_fields() {
        let meta = parse_apk_name("random-build-artifact.zip");
        assert_eq!(meta, ApkMeta::default());
        let meta = parse_apk_name("app-v1.2.3-QA-build-notanumber-release.apk");
        assert_eq!(meta, ApkMeta::default());
    }

    #[test]
    fn missing_optional_parts_still_parse() {
        let meta = parse_apk_name("shop-v1.2.3-build-7-release-RN-from-01-01-2026.apk");
        assert_eq!(meta.version.as_deref(), Some("1.2.3"));
        assert_eq!(meta.env, None);
        assert_eq!(meta.build, Some(7));
        assert_eq!(meta.flavor.as_deref(), Some("release"));
        assert_eq!(meta.date.as_deref(), Some("01-01-2026"));
    }

    #[test]
    fn parses_listing_fixture() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<EnumerationResults ServiceEndpoint="https://storage.example.com">
  <Prefix>APKs/</Prefix>
  <MaxResults>2</MaxResults>
  <Blobs>
    <Blob>
      <Name>APKs/shop-v0.0.4-QA-build-4-release-RN-from-07-07-2026.apk</Name>
      <Url>https://storage.example.com/builds/APKs/shop-v0.0.4-QA-build-4-release-RN-from-07-07-2026.apk</Url>
      <Properties>
        <Last-Modified>Mon, 07 Jul 2026 09:12:44 GMT</Last-Modified>
        <Content-Length>85689296</Content-Length>
        <Content-MD5>1B2M2Y8AsgTpgAmY7PhCfg==</Content-MD5>
        <BlobType>BlockBlob</BlobType>
      </Properties>
    </Blob>
    <Blob>
      <Name>APKs/shop-v0.0.5-PROD-build-5-release-RN-from-07-07-2026.apk</Name>
      <Url>https://storage.example.com/builds/APKs/shop-v0.0.5-PROD-build-5-release-RN-from-07-07-2026.apk</Url>
      <Properties>
        <Last-Modified>Tue, 07 Jul 2026 10:30:00 GMT</Last-Modified>
        <Content-Length>220145971</Content-Length>
        <Content-MD5>x0.png==</Content-MD5>
        <BlobType>BlockBlob</BlobType>
      </Properties>
    </Blob>
  </Blobs>
  <NextMarker>/builds/APKs/shop-v0.0.5</NextMarker>
</EnumerationResults>"#;
        let blobs = parse_listing(xml);
        assert_eq!(blobs.len(), 2);
        assert_eq!(
            blobs[0].name,
            "APKs/shop-v0.0.4-QA-build-4-release-RN-from-07-07-2026.apk"
        );
        assert_eq!(
            blobs[0].url,
            "https://storage.example.com/builds/APKs/shop-v0.0.4-QA-build-4-release-RN-from-07-07-2026.apk"
        );
        assert_eq!(blobs[0].last_modified, "Mon, 07 Jul 2026 09:12:44 GMT");
        assert_eq!(blobs[0].content_length, 85689296);
        assert_eq!(blobs[1].content_length, 220145971);
        assert_eq!(
            xml_tag(xml, "NextMarker").as_deref(),
            Some("/builds/APKs/shop-v0.0.5")
        );
    }

    #[test]
    fn xml_unescape_decodes_entities() {
        assert_eq!(xml_unescape("a&amp;b"), "a&b");
        assert_eq!(xml_unescape("&lt;x&gt; &quot;q&quot;"), "<x> \"q\"");
    }

    #[test]
    fn rfc1123_keys_sort_chronologically() {
        let older = rfc1123_key("Mon, 07 Jul 2026 09:12:44 GMT");
        let newer = rfc1123_key("Tue, 07 Jul 2026 10:30:00 GMT");
        let much_later = rfc1123_key("Fri, 17 Jul 2026 08:00:00 GMT");
        assert!(older < newer);
        assert!(newer < much_later);
        assert_eq!(rfc1123_key("garbage"), (0, 0, 0, 0, 0, 0));
    }

    #[test]
    fn list_url_accepts_schemes_and_trims() {
        assert_eq!(
            normalize_list_url("  https://example.com/contenidos?restype=container  ")
                .unwrap()
                .as_str(),
            "https://example.com/contenidos?restype=container"
        );
        assert_eq!(
            normalize_list_url("http://127.0.0.1:10000/contenidos")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:10000/contenidos"
        );
    }

    #[test]
    fn list_url_rejects_missing_scheme() {
        let err = normalize_list_url("example.com/contenidos").unwrap_err();
        assert_eq!(
            err,
            "apks.list_url must start with http:// or https://: example.com/contenidos"
        );
    }

    #[test]
    fn list_url_rejects_empty_input() {
        assert_eq!(normalize_list_url("   ").unwrap_err(), "URL is required");
    }

    #[test]
    fn test_listing_reports_invalid_url_without_network() {
        let result = tokio::runtime::Runtime::new().unwrap().block_on(async {
            let a = count_listed_apks("   ").await;
            let b = count_listed_apks("example.com/contenidos").await;
            (a, b)
        });
        let (empty, no_scheme) = result;
        assert!(!empty.ok);
        assert_eq!(empty.count, None);
        assert_eq!(empty.error.as_deref(), Some("URL is required"));
        assert!(!no_scheme.ok);
        assert_eq!(
            no_scheme.error.as_deref(),
            Some("apks.list_url must start with http:// or https://: example.com/contenidos")
        );
    }

    #[test]
    fn test_result_serializes_count_or_error() {
        let ok = TestApksListResult {
            ok: true,
            count: Some(3),
            error: None,
        };
        let json = serde_json::to_string(&ok).unwrap();
        assert_eq!(json, r#"{"ok":true,"count":3}"#);
        let failed = TestApksListResult {
            ok: false,
            count: None,
            error: Some("boom".into()),
        };
        let json = serde_json::to_string(&failed).unwrap();
        assert_eq!(json, r#"{"ok":false,"error":"boom"}"#);
    }

    async fn serve_once(declared: usize, body: Vec<u8>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n"
            );
            sock.write_all(head.as_bytes()).await.unwrap();
            sock.write_all(&body).await.unwrap();
            sock.flush().await.unwrap();
        });
        format!("http://{addr}/a.apk")
    }

    fn scratch_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-apks-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn truncated_download_keeps_existing_file_and_leaves_no_part() {
        let dir = scratch_dir("trunc");
        std::fs::write(dir.join("a.apk"), vec![7u8; 1000]).unwrap();
        let url = serve_once(1000, vec![1u8; 7]).await;
        let result = download_apk(&dir, &url, "a.apk", None, |_| {}).await;
        assert!(result.is_err());
        assert_eq!(std::fs::read(dir.join("a.apk")).unwrap(), vec![7u8; 1000]);
        assert!(!dir.join("a.apk.part").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn complete_download_replaces_file_through_part() {
        let dir = scratch_dir("ok");
        std::fs::write(dir.join("a.apk"), b"old").unwrap();
        let url = serve_once(5, b"fresh".to_vec()).await;
        let path = download_apk(&dir, &url, "a.apk", None, |_| {}).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"fresh");
        assert!(!dir.join("a.apk.part").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn download_rejects_length_differing_from_expected_size() {
        let dir = scratch_dir("expected");
        let url = serve_once(5, b"fresh".to_vec()).await;
        let result = download_apk(&dir, &url, "a.apk", Some(9), |_| {}).await;
        assert!(result.is_err());
        assert!(!dir.join("a.apk").exists());
        assert!(!dir.join("a.apk.part").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn part_files_are_recognized_as_partial_downloads() {
        assert!(is_partial_download("a.apk.part"));
        assert!(!is_partial_download("a.apk"));
    }
}
