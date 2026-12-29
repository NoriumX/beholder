pub const MAX_RADIUS: u32 = 64;

use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use thiserror::Error;
use toml_edit::{DocumentMut, Item, Table, TableLike, Value};

mod share;
pub use share::{load_share, update_share, ShareConfig};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ColorOverrides {
    pub bg: Option<String>,
    pub surface: Option<String>,
    pub surface_2: Option<String>,
    pub line: Option<String>,
    pub text: Option<String>,
    pub muted: Option<String>,
    pub accent: Option<String>,
    pub ok: Option<String>,
    pub warn: Option<String>,
    pub danger: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConsoleConfig {
    #[serde(default = "default_ring_lines")]
    pub ring_lines: u32,
    #[serde(default = "default_show_tid")]
    pub show_tid: bool,
    #[serde(default = "default_console_buffer")]
    pub default_buffer: String,
}

fn default_ring_lines() -> u32 {
    10000
}
fn default_show_tid() -> bool {
    false
}
fn default_console_buffer() -> String {
    "main".into()
}

impl Default for ConsoleConfig {
    fn default() -> Self {
        ConsoleConfig {
            ring_lines: default_ring_lines(),
            show_tid: default_show_tid(),
            default_buffer: default_console_buffer(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmulatorGpu {
    Auto,
    Host,
    Software,
}

impl EmulatorGpu {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Host => "host",
            Self::Software => "software",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EmulatorConfig {
    pub gpu: Option<EmulatorGpu>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LabConfig {
    #[serde(default)]
    pub dir: Option<String>,
    #[serde(default)]
    pub canvas_taps: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_panels: Vec<LabPanel>,
    pub preview: Option<LabPreview>,
    pub sqlite: Option<LabSqlite>,
    pub comparison: Option<LabComparison>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub impact: std::collections::BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabPanel {
    Scenarios,
    Setup,
    Agent,
    Tools,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabPreview {
    pub fleet: String,
    pub adb_port: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LabComparison {
    pub app: String,
    pub target: String,
    pub environment: String,
    pub fixture: String,
    pub service_revisions: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LabSqlite {
    pub app: String,
    pub database: String,
    pub table: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentConfig {
    #[serde(default = "default_agent_enabled")]
    pub enabled: bool,
    #[serde(default = "default_agent_bind")]
    pub bind: String,
    #[serde(default = "default_max_body_chars")]
    pub max_body_chars: usize,
    #[serde(default = "default_ring_requests")]
    pub ring_requests: usize,
    #[serde(default = "default_console_lines")]
    pub console_lines: usize,
    #[serde(default)]
    pub lab_runs: bool,
    #[serde(default)]
    pub controls: Vec<String>,
}

fn default_agent_enabled() -> bool {
    true
}
fn default_agent_bind() -> String {
    "127.0.0.1:0".into()
}
fn default_max_body_chars() -> usize {
    2048
}
fn default_ring_requests() -> usize {
    5000
}
fn default_console_lines() -> usize {
    200
}

impl Default for AgentConfig {
    fn default() -> Self {
        AgentConfig {
            enabled: default_agent_enabled(),
            bind: default_agent_bind(),
            max_body_chars: default_max_body_chars(),
            ring_requests: default_ring_requests(),
            console_lines: default_console_lines(),
            lab_runs: false,
            controls: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ApksConfig {
    #[serde(default = "default_apks_list_url")]
    pub list_url: String,
    #[serde(default)]
    pub download_dir: Option<String>,
}

fn default_apks_list_url() -> String {
    String::new()
}

impl Default for ApksConfig {
    fn default() -> Self {
        ApksConfig {
            list_url: default_apks_list_url(),
            download_dir: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MetroConfig {
    #[serde(default = "default_metro_port")]
    pub port: u16,
    #[serde(default)]
    pub capture: bool,
}

fn default_metro_port() -> u16 {
    8081
}

impl Default for MetroConfig {
    fn default() -> Self {
        MetroConfig {
            port: default_metro_port(),
            capture: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MetricsConfig {
    #[serde(default = "default_sample_device")]
    pub sample_device: bool,
}

fn default_sample_device() -> bool {
    true
}

impl Default for MetricsConfig {
    fn default() -> Self {
        MetricsConfig {
            sample_device: default_sample_device(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct WindowConfig {
    #[serde(default)]
    pub sidebar_opacity: Option<u32>,
    #[serde(default)]
    pub main_pane_glass: Option<bool>,
    #[serde(default)]
    pub blur_radius: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProxyConfig {
    #[serde(default = "default_tls_bypass_hosts")]
    pub tls_bypass_hosts: Vec<String>,
    #[serde(default)]
    pub rules: Vec<HostRule>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum HostAction {
    Skip,
    Block,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostRule {
    pub host: String,
    pub action: HostAction,
    #[serde(default = "default_rule_enabled")]
    pub enabled: bool,
}

fn default_rule_enabled() -> bool {
    true
}

const INVALID_HOST_HINT: &str = "enter a host like api.example.com or *.example.com";

pub fn normalize_host(raw: &str) -> Result<String, String> {
    let host = raw.trim().to_ascii_lowercase();
    let invalid = || format!("invalid host \"{}\": {INVALID_HOST_HINT}", raw.trim());
    let name = host.strip_prefix("*.").unwrap_or(&host);
    if name.is_empty() {
        return Err(invalid());
    }
    let valid_label = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    if !name.split('.').all(valid_label) {
        return Err(invalid());
    }
    Ok(host)
}

pub fn validate_rules(rules: Vec<HostRule>) -> Result<Vec<HostRule>, String> {
    let mut seen = std::collections::HashSet::new();
    rules
        .into_iter()
        .map(|rule| {
            let host = normalize_host(&rule.host)?;
            if !seen.insert(host.clone()) {
                return Err(format!("duplicate rule for host \"{host}\""));
            }
            Ok(HostRule { host, ..rule })
        })
        .collect()
}

fn default_tls_bypass_hosts() -> Vec<String> {
    vec![
        "www.google.com".into(),
        "connectivitycheck.gstatic.com".into(),
        "play.googleapis.com".into(),
    ]
}

impl Default for ProxyConfig {
    fn default() -> Self {
        ProxyConfig {
            tls_bypass_hosts: default_tls_bypass_hosts(),
            rules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct RoutesConfig {
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UiConfig {
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default = "default_tint")]
    pub tint: String,
    #[serde(default = "default_ui_size")]
    pub ui_font_size: u32,
    #[serde(default = "default_mono_size")]
    pub mono_font_size: u32,
    #[serde(default = "default_row_height")]
    pub row_height: u32,
    #[serde(default)]
    pub mono_font_family: Option<String>,
    #[serde(default)]
    pub colors: ColorOverrides,
    #[serde(default)]
    pub console: ConsoleConfig,
    #[serde(default)]
    pub agent: AgentConfig,
    #[serde(default)]
    pub apks: ApksConfig,
    #[serde(default)]
    pub metro: MetroConfig,
    #[serde(default)]
    pub metrics: MetricsConfig,
    #[serde(default)]
    pub proxy: ProxyConfig,
    #[serde(default)]
    pub routes: RoutesConfig,
    #[serde(default)]
    pub screenmap: bh_screenmap::Options,
    #[serde(default)]
    pub emulator: EmulatorConfig,
    #[serde(default)]
    pub lab: LabConfig,
    #[serde(default)]
    pub window: WindowConfig,
}

fn default_theme() -> String {
    "system".into()
}
fn default_accent() -> String {
    "blue".into()
}
fn default_tint() -> String {
    "none".into()
}
fn default_ui_size() -> u32 {
    13
}
fn default_mono_size() -> u32 {
    12
}
fn default_row_height() -> u32 {
    34
}

impl Default for UiConfig {
    fn default() -> Self {
        UiConfig {
            theme: default_theme(),
            accent: default_accent(),
            tint: default_tint(),
            ui_font_size: default_ui_size(),
            mono_font_size: default_mono_size(),
            row_height: default_row_height(),
            mono_font_family: None,
            colors: ColorOverrides::default(),
            console: ConsoleConfig::default(),
            agent: AgentConfig::default(),
            apks: ApksConfig::default(),
            metro: MetroConfig::default(),
            metrics: MetricsConfig::default(),
            proxy: ProxyConfig::default(),
            routes: RoutesConfig::default(),
            screenmap: bh_screenmap::Options::default(),
            emulator: EmulatorConfig::default(),
            lab: LabConfig::default(),
            window: WindowConfig::default(),
        }
    }
}

pub fn normalize_accent_color(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let hex = trimmed
        .strip_prefix('#')
        .ok_or_else(|| format!("invalid accent color: {raw}"))?;
    let expanded: String = if hex.len() == 3 {
        hex.chars().flat_map(|c| [c, c]).collect()
    } else if hex.len() == 6 {
        hex.to_string()
    } else {
        return Err(format!("invalid accent color: {raw}"));
    };
    if !expanded.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("invalid accent color: {raw}"));
    }
    Ok(Some(format!("#{expanded}").to_lowercase()))
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("parse error: {0}")]
    Parse(String),
}

const TEMPLATE_HEADER: &str = "# Beholder UI configuration\n# Edit and save - changes apply live.\n# Custom colors are optional: uncomment or add under [colors].\n\n";

const METRO_CAPTURE_DOC: &str = "# capture = true also records Metro traffic to loopback on the metro port;\n# false (default) relays it as a pass-through without recording\n";

const METRICS_DOC: &str = "# sample_device = true reads the captured app's memory, CPU and frames over adb\n# every 2.5 seconds for the Metrics view; false stops those reads\n";

const PROXY_TLS_BYPASS_DOC: &str = "# tls_bypass_hosts = CONNECT tunnels to these hosts are relayed without TLS\n# interception so Android network validation probes see the real certificates;\n# set to an empty list to intercept everything\n# [[proxy.rules]] = per-host rules, one block per host with host, action and\n# enabled; action \"skip\" relays the host without TLS interception and without\n# recording, action \"block\" refuses it with 403 and never dials it, and block\n# wins over skip; a disabled rule has no effect; hosts are exact or\n# \"*.example.com\" (subdomains only), compared case-insensitively; rules and\n# tls_bypass_hosts apply live to new connections while a capture is running\n";

const ROUTES_DOC: &str = "# files = absolute paths of route files that redirect matching requests to\n# local services; every route starts disabled and is toggled in the Routes view\n";

const SCREENMAP_DOC: &str = "# screen map built from screen views and taps; app names the saved map (empty =\n# the captured package or the focused app), project is an optional absolute\n# React Native project folder read for declared screens;\n# taps = false stops the tap recorder that reads touches and UI snapshots over adb;\n# ignore lists screen view names that are states, not screens, and are skipped;\n# the remaining keys say which request reports screen views and how to read it\n";

const WINDOW_OVERRIDE_DOC: &str = "# keys are optional per-field overrides; unset fields follow the mode's\n# curated look, so delete the section to return to it\n# sidebar_opacity = 86      # 0-100, 100 = solid\n# main_pane_glass = false   # also glaze the request panes\n# blur_radius = 30          # 0-64, desktop blur behind the glaze\n";

pub fn config_path(app_data: &std::path::Path) -> PathBuf {
    app_data.join("config.toml")
}

static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn load(dir: &Path) -> Result<UiConfig, ConfigError> {
    if !config_path(dir).exists() {
        let config = UiConfig::default();
        write_config(dir, &config)?;
        return Ok(config);
    }
    read(dir)
}

fn read(dir: &Path) -> Result<UiConfig, ConfigError> {
    let path = config_path(dir);
    if !path.exists() {
        return Ok(UiConfig::default());
    }
    let raw = std::fs::read_to_string(&path)?;
    let mut config = parse(&raw)?;
    config.window.sidebar_opacity = config.window.sidebar_opacity.map(|v| v.min(100));
    config.window.blur_radius = config
        .window
        .blur_radius
        .map(|v| v.min(MAX_RADIUS));
    Ok(config)
}

fn parse(raw: &str) -> Result<UiConfig, ConfigError> {
    toml::from_str(raw).map_err(|e| ConfigError::Parse(e.to_string()))
}

pub fn write_config(dir: &Path, config: &UiConfig) -> Result<(), ConfigError> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    write_locked(dir, config)
}

pub fn update(
    dir: &Path,
    change: impl FnOnce(&mut UiConfig),
) -> Result<(UiConfig, bool), ConfigError> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let current = read(dir)?;
    let mut next = current.clone();
    change(&mut next);
    let changed = next != current;
    if changed {
        write_locked(dir, &next)?;
    }
    Ok((next, changed))
}

fn write_locked(dir: &Path, config: &UiConfig) -> Result<(), ConfigError> {
    std::fs::create_dir_all(dir)?;
    let path = config_path(dir);
    let body = match std::fs::read_to_string(&path) {
        Ok(raw) => edit(&raw, config)?,
        Err(e) if e.kind() == ErrorKind::NotFound => template(config)?,
        Err(e) => return Err(e.into()),
    };
    replace_file(&path, &body).map_err(ConfigError::Io)
}

fn template(config: &UiConfig) -> Result<String, ConfigError> {
    let body = toml::to_string_pretty(config).map_err(|e| ConfigError::Parse(e.to_string()))?;
    let body = [
        ("metro", METRO_CAPTURE_DOC),
        ("metrics", METRICS_DOC),
        ("proxy", PROXY_TLS_BYPASS_DOC),
        ("routes", ROUTES_DOC),
        ("screenmap", SCREENMAP_DOC),
        ("window", WINDOW_OVERRIDE_DOC),
    ]
    .iter()
    .fold(body, |body, (section, doc)| {
        body.replacen(
            &format!("\n[{section}]\n"),
            &format!("\n[{section}]\n{doc}"),
            1,
        )
    });
    Ok(format!("{TEMPLATE_HEADER}{body}"))
}

fn edit(raw: &str, config: &UiConfig) -> Result<String, ConfigError> {
    let invalid = |e: String| ConfigError::Parse(e);
    let known = toml::Table::try_from(parse(raw)?).map_err(|e| invalid(e.to_string()))?;
    let next = toml::Table::try_from(config).map_err(|e| invalid(e.to_string()))?;
    let mut document = raw
        .parse::<DocumentMut>()
        .map_err(|e| invalid(e.to_string()))?;
    merge(document.as_table_mut(), &known, &next)?;
    Ok(document.to_string())
}

fn merge(
    target: &mut dyn TableLike,
    known: &toml::Table,
    next: &toml::Table,
) -> Result<(), ConfigError> {
    for key in known.keys().filter(|key| !next.contains_key(*key)) {
        target.remove(key);
    }
    for (key, value) in next {
        let previous = known.get(key);
        if previous == Some(value) {
            continue;
        }
        if let toml::Value::Table(table) = value {
            let exists = target.get(key).is_some_and(Item::is_table_like);
            if !exists {
                let mut created = Table::new();
                created.decor_mut().set_prefix("\n");
                target.insert(key, Item::Table(created));
            }
            let previous = previous
                .and_then(toml::Value::as_table)
                .filter(|_| exists)
                .cloned()
                .unwrap_or_default();
            if let Some(child) = target.get_mut(key).and_then(Item::as_table_like_mut) {
                merge(child, &previous, table)?;
            }
            continue;
        }
        if let Some(tables) = array_of_tables(key, value)? {
            target.insert(key, tables);
            continue;
        }
        let mut replacement = value
            .to_string()
            .parse::<Value>()
            .map_err(|e| ConfigError::Parse(e.to_string()))?;
        match target.get_mut(key).and_then(Item::as_value_mut) {
            Some(current) => {
                *replacement.decor_mut() = current.decor().clone();
                *current = replacement;
            }
            None => {
                target.insert(key, Item::Value(replacement));
            }
        }
    }
    Ok(())
}

fn array_of_tables(key: &str, value: &toml::Value) -> Result<Option<Item>, ConfigError> {
    let toml::Value::Array(items) = value else {
        return Ok(None);
    };
    if items.is_empty() || !items.iter().all(toml::Value::is_table) {
        return Ok(None);
    }
    let mut single = toml::Table::new();
    single.insert(key.to_string(), value.clone());
    let text = toml::to_string(&single).map_err(|e| ConfigError::Parse(e.to_string()))?;
    let document = text
        .parse::<DocumentMut>()
        .map_err(|e| ConfigError::Parse(e.to_string()))?;
    Ok(document.get(key).filter(|item| item.is_array_of_tables()).cloned())
}

fn replace_file(path: &Path, body: &str) -> std::io::Result<()> {
    let mut target = path.to_path_buf();
    for _ in 0..8 {
        let Ok(link) = std::fs::read_link(&target) else {
            break;
        };
        target = target.parent().unwrap_or(Path::new("")).join(link);
    }
    let permissions = std::fs::metadata(&target).ok().map(|m| m.permissions());
    if permissions.as_ref().is_some_and(|p| p.readonly()) {
        return Err(std::io::Error::new(
            ErrorKind::PermissionDenied,
            "config file is read-only",
        ));
    }
    let temporary = target.with_extension(format!("toml.{}.tmp", std::process::id()));
    let written = std::fs::File::create(&temporary).and_then(|mut file| {
        file.write_all(body.as_bytes())?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        file.sync_all()?;
        std::fs::rename(&temporary, &target)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_comparison_requires_pins_and_keeps_path_mappings() {
        let raw = r#"
            [lab.impact]
            "src/cart/" = ["suites/cart.toml"]
            [lab.comparison]
            app = "dev.sample"
            target = "http://127.0.0.1:9090"
            environment = "demo"
            fixture = "cart-v2"
        "#;
        assert!(parse(raw).is_err());
        let config = parse(&format!("{raw}\nservice_revisions = {{ cart = '2' }}")).unwrap();
        assert_eq!(config.lab.impact["src/cart/"], ["suites/cart.toml"]);
        assert_eq!(config.lab.comparison.unwrap().service_revisions["cart"], "2");
    }

    #[test]
    fn lab_sqlite_requires_an_explicit_app_database_and_table() {
        assert!(parse("[lab]").unwrap().lab.sqlite.is_none());
        let config = "[lab.sqlite]\napp = 'dev.sample'\ndatabase = 'draft.db'\n";
        assert!(parse(config).is_err());
        let original = format!("{config}table = 'stages'");
        let parsed = parse(&original).unwrap();
        let saved = parse(&edit(&original, &parsed).unwrap()).unwrap();
        assert_eq!(saved.lab.sqlite.unwrap().table, "stages");
    }

    #[test]
    fn lab_panels_round_trip_and_reset_without_changing_setup() {
        let raw = "[lab]\ndir = 'lab'\nhidden_panels = ['agent', 'tools']\n";
        let mut config = parse(raw).unwrap();
        assert_eq!(config.lab.hidden_panels, [LabPanel::Agent, LabPanel::Tools]);
        config.lab.hidden_panels = vec![LabPanel::Scenarios, LabPanel::Setup];
        let saved = edit(raw, &config).unwrap();
        assert_eq!(parse(&saved).unwrap().lab, config.lab);
        config.lab.hidden_panels.clear();
        let reset = parse(&edit(&saved, &config).unwrap()).unwrap();
        assert_eq!(reset.lab, config.lab);
        assert!(parse("[lab]\nhidden_panels = ['unknown']").is_err());
    }

    #[test]
    fn private_preview_requires_both_settings_and_survives_edits() {
        assert!(parse("").unwrap().lab.preview.is_none());
        let header = "[lab.preview]\nfleet = '/tmp/lab/pair.json'\n";
        assert!(parse(header).is_err());
        let raw = format!("{header}adb_port = 41234\n");
        let mut config = parse(&raw).unwrap();
        config.lab.canvas_taps = true;
        let saved = parse(&edit(&raw, &config).unwrap()).unwrap();
        assert_eq!(saved.lab.preview, config.lab.preview);
        assert!(parse(&format!("{raw}port = 5037")).is_err());
    }

    #[test]
    fn canvas_taps_require_an_explicit_lab_opt_in() {
        assert!(!parse("").unwrap().lab.canvas_taps);
        let original = "[lab]\ndir = 'lab'\n";
        let mut config = parse(original).unwrap();
        assert!(!config.lab.canvas_taps);
        config.lab.canvas_taps = true;
        let saved = parse(&edit(original, &config).unwrap()).unwrap();
        assert!(saved.lab.canvas_taps);
        assert_eq!(saved.lab.dir.as_deref(), Some("lab"));
        assert!(parse("[lab]\ncanvas_taps = 'true'").is_err());
    }

    #[test]
    fn tint_defaults_to_none_and_roundtrips() {
        assert_eq!(parse("").unwrap().tint, "none");
        let config = parse("tint = \"blue\"\n").unwrap();
        assert_eq!(config.tint, "blue");
        let raw = edit("theme = \"dark\"\n", &config).unwrap();
        assert!(raw.contains("tint = \"blue\""), "{raw}");
    }

    #[test]
    fn normalize_accent_color_accepts_none_and_blank() {
        assert_eq!(normalize_accent_color(None).unwrap(), None);
        assert_eq!(normalize_accent_color(Some("")).unwrap(), None);
        assert_eq!(normalize_accent_color(Some("   ")).unwrap(), None);
    }

    #[test]
    fn normalize_accent_color_lowercases_six_digit_hex() {
        assert_eq!(
            normalize_accent_color(Some("#FF00AA")).unwrap(),
            Some("#ff00aa".into())
        );
    }

    #[test]
    fn normalize_accent_color_expands_three_digit_hex() {
        assert_eq!(
            normalize_accent_color(Some("#F0a")).unwrap(),
            Some("#ff00aa".into())
        );
    }

    #[test]
    fn normalize_accent_color_rejects_non_hex_shapes() {
        assert!(normalize_accent_color(Some("ff00aa")).is_err());
        assert!(normalize_accent_color(Some("#GGGGGG")).is_err());
        assert!(normalize_accent_color(Some("#12345")).is_err());
        assert!(normalize_accent_color(Some("#1234567")).is_err());
        assert!(normalize_accent_color(Some("red")).is_err());
    }

    #[test]
    fn roundtrip_toml_with_custom_accent_command_shape() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-accent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = UiConfig::default();
        config.colors.accent = normalize_accent_color(Some("#22D3EE")).unwrap();
        write_config(&dir, &config).unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.colors.accent, Some("#22d3ee".into()));
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("accent = \"#22d3ee\""));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn roundtrip_toml_with_overrides() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = UiConfig::default();
        config.mono_font_size = 13;
        config.mono_font_family = Some("JetBrains Mono".into());
        config.colors.accent = Some("#22d3ee".into());
        write_config(&dir, &config).unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded, config);
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.starts_with("# Beholder UI configuration"));
        assert!(raw.contains("mono_font_size = 13"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn emulator_gpu_is_optional_and_only_accepts_supported_modes() {
        assert_eq!(parse("").unwrap().emulator.gpu, None);
        for mode in ["auto", "host", "software"] {
            let raw = format!("[emulator]\ngpu = '{mode}'");
            let config = parse(&raw).unwrap();
            assert_eq!(config.emulator.gpu.unwrap().as_str(), mode);
            assert_eq!(parse(&edit(&raw, &config).unwrap()).unwrap(), config);
        }
        assert!(parse("[emulator]\ngpu = 'unknown'").is_err());
    }

    #[test]
    fn defaults_when_missing_fields() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-def-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.theme, "carbon");
        assert_eq!(loaded.ui_font_size, 13);
        assert_eq!(loaded.row_height, 34);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn roundtrip_toml_with_console_section() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-console-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = UiConfig::default();
        config.console.ring_lines = 5000;
        config.console.show_tid = true;
        config.console.default_buffer = "system".into();
        write_config(&dir, &config).unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded, config);
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("[console]"));
        assert!(raw.contains("ring_lines = 5000"));
        assert!(raw.contains("show_tid = true"));
        assert!(raw.contains("default_buffer = \"system\""));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn console_defaults_when_section_missing() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-console-def-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.console, ConsoleConfig::default());
        assert_eq!(loaded.console.ring_lines, 10000);
        assert!(!loaded.console.show_tid);
        assert_eq!(loaded.console.default_buffer, "main");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn agent_defaults_when_section_missing() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-agent-def-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.agent, AgentConfig::default());
        assert!(loaded.agent.enabled);
        assert_eq!(loaded.agent.bind, "127.0.0.1:0");
        assert!(loaded.agent.controls.is_empty());
        std::fs::write(config_path(&dir), "[agent]\ncontrols = ['lab_edit', 'database']\n").unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.agent.controls, ["lab_edit", "database"]);
        assert!(!loaded.agent.lab_runs);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn roundtrip_toml_with_apks_section() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-apks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = UiConfig::default();
        config.apks.list_url = "https://example.com/contenidos?restype=container&comp=list".into();
        config.apks.download_dir = Some("~/Downloads/beholder-apks".into());
        write_config(&dir, &config).unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded, config);
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("[apks]"));
        assert!(raw.contains(
            "list_url = \"https://example.com/contenidos?restype=container&comp=list\""
        ));
        assert!(raw.contains("download_dir = \"~/Downloads/beholder-apks\""));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn apks_defaults_when_section_missing() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-apks-def-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.apks, ApksConfig::default());
        assert!(loaded.apks.list_url.is_empty());
        assert!(loaded.apks.download_dir.is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn apks_download_dir_defaults_when_key_missing() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-apks-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            config_path(&dir),
            "[apks]\nlist_url = \"https://example.com/contenidos\"\n",
        )
        .unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.apks.list_url, "https://example.com/contenidos");
        assert!(loaded.apks.download_dir.is_none());
        let mut config = UiConfig::default();
        config.apks.list_url = "https://example.com/contenidos".into();
        write_config(&dir, &config).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(!raw.contains("download_dir"));
        let reloaded = load(&dir).unwrap();
        assert_eq!(reloaded, config);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn metro_defaults_when_section_missing() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-metro-def-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.metro, MetroConfig::default());
        assert_eq!(loaded.metro.port, 8081);
        assert!(!loaded.metro.capture);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn roundtrip_toml_with_metro_section() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-metro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = UiConfig::default();
        config.metro.port = 8082;
        config.metro.capture = true;
        write_config(&dir, &config).unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded, config);
        assert_eq!(loaded.metro.port, 8082);
        assert!(loaded.metro.capture);
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("[metro]"));
        assert!(raw.contains("port = 8082"));
        assert!(raw.contains("capture = true\n"));
        assert!(!metro_section(&raw).contains("bypass"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn metro_capture_defaults_false_in_written_template() {
        let dir = std::env::temp_dir().join(format!(
            "bh-cfg-metro-tpl-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let config = UiConfig::default();
        write_config(&dir, &config).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("# capture = true also records Metro traffic"));
        assert!(raw.contains("capture = false"));
        assert!(!metro_section(&raw).contains("bypass"));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn metro_section(raw: &str) -> String {
        raw.split("[metro]")
            .nth(1)
            .unwrap_or("")
            .split('[')
            .next()
            .unwrap_or("")
            .to_string()
    }

    #[test]
    fn routes_default_to_an_empty_documented_section() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-routes-def-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        let loaded = load(&dir).unwrap();
        assert!(loaded.routes.files.is_empty());
        std::fs::remove_file(config_path(&dir)).unwrap();
        write_config(&dir, &loaded).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("[routes]\n# files = absolute paths of route files"));
        assert!(raw.contains("files = []"));
        assert_eq!(load(&dir).unwrap(), loaded);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn roundtrip_toml_with_routes_section() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-routes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = UiConfig::default();
        config.routes.files = vec!["/abs/path/routes.json".into()];
        write_config(&dir, &config).unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded, config);
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("/abs/path/routes.json"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn proxy_defaults_when_section_missing() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-proxy-def-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.proxy, ProxyConfig::default());
        assert_eq!(
            loaded.proxy.tls_bypass_hosts,
            vec![
                "www.google.com".to_string(),
                "connectivitycheck.gstatic.com".to_string(),
                "play.googleapis.com".to_string(),
            ]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn roundtrip_toml_with_proxy_section() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-proxy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = UiConfig::default();
        config.proxy.tls_bypass_hosts = vec!["internal.example.com".into()];
        write_config(&dir, &config).unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded, config);
        assert_eq!(loaded.proxy.tls_bypass_hosts, vec!["internal.example.com"]);
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("[proxy]"));
        assert!(raw.contains("internal.example.com"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn host_rules_default_empty() {
        assert!(UiConfig::default().proxy.rules.is_empty());
    }

    #[test]
    fn host_rules_roundtrip_in_config_order() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = UiConfig::default();
        config.proxy.rules = vec![
            HostRule {
                host: "*.b2clogin.com".into(),
                action: HostAction::Skip,
                enabled: true,
            },
            HostRule {
                host: "telemetry.example.com".into(),
                action: HostAction::Block,
                enabled: false,
            },
        ];
        write_config(&dir, &config).unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.proxy.rules, config.proxy.rules);
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("[[proxy.rules]]"));
        assert!(raw.contains("# [[proxy.rules]] = per-host rules"));
        assert!(!raw.contains("block_hosts"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn host_rule_enabled_defaults_to_true() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-rules-def-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            config_path(&dir),
            "[[proxy.rules]]\nhost = \"a.example.com\"\naction = \"block\"\n",
        )
        .unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.proxy.rules.len(), 1);
        assert!(loaded.proxy.rules[0].enabled);
        assert_eq!(loaded.proxy.rules[0].action, HostAction::Block);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn invalid_host_rule_action_is_a_parse_error() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-rules-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            config_path(&dir),
            "[[proxy.rules]]\nhost = \"a.example.com\"\naction = \"allow\"\n",
        )
        .unwrap();
        assert!(matches!(load(&dir), Err(ConfigError::Parse(_))));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn updating_rules_preserves_comments_and_other_sections() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-rules-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            config_path(&dir),
            "# my note\ntheme = \"carbon\"\n\n[proxy]\n# keep me\ntls_bypass_hosts = [\"a.example.com\"]\n\n[[proxy.rules]]\nhost = \"old.example.com\"\naction = \"skip\"\nenabled = true\n\n[routes]\nfiles = [\"/x.json\"]\n",
        )
        .unwrap();
        let (next, changed) = update(&dir, |c| {
            c.proxy.rules = vec![
                HostRule {
                    host: "new.example.com".into(),
                    action: HostAction::Block,
                    enabled: true,
                },
                HostRule {
                    host: "*.b2clogin.com".into(),
                    action: HostAction::Skip,
                    enabled: false,
                },
            ];
        })
        .unwrap();
        assert!(changed);
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("# my note"));
        assert!(raw.contains("# keep me"));
        assert!(raw.contains("/x.json"));
        assert!(!raw.contains("old.example.com"));
        assert_eq!(load(&dir).unwrap(), next);
        let (cleared, changed) = update(&dir, |c| c.proxy.rules.clear()).unwrap();
        assert!(changed);
        assert!(cleared.proxy.rules.is_empty());
        assert!(load(&dir).unwrap().proxy.rules.is_empty());
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("# keep me"));
        assert!(raw.contains("/x.json"));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn rule(host: &str, action: HostAction) -> HostRule {
        HostRule {
            host: host.into(),
            action,
            enabled: true,
        }
    }

    #[test]
    fn validate_rules_accepts_exact_and_wildcard_hosts() {
        let rules = vec![
            rule("API.Example.com", HostAction::Skip),
            rule("*.b2clogin.com", HostAction::Block),
            rule(" localhost ", HostAction::Skip),
            rule("10.0.2.2", HostAction::Skip),
        ];
        let valid = validate_rules(rules).unwrap();
        let hosts: Vec<&str> = valid.iter().map(|r| r.host.as_str()).collect();
        assert_eq!(
            hosts,
            vec!["api.example.com", "*.b2clogin.com", "localhost", "10.0.2.2"]
        );
    }

    #[test]
    fn validate_rules_rejects_malformed_hosts() {
        for bad in [
            "",
            "   ",
            "https://example.com",
            "example.com:443",
            "example.com/path",
            "exa mple.com",
            "*",
            "*.",
            "*example.com",
            "a.*.example.com",
            "foo..example.com",
            ".example.com",
            "example.com.",
            "-bad.example.com",
            "user@example.com",
            "example.com?x=1",
        ] {
            let result = validate_rules(vec![rule(bad, HostAction::Skip)]);
            assert!(result.is_err(), "expected {bad:?} to be rejected");
        }
    }

    #[test]
    fn validate_rules_rejects_duplicates_case_insensitively() {
        let err = validate_rules(vec![
            rule("Example.com", HostAction::Skip),
            rule("example.COM", HostAction::Block),
        ])
        .unwrap_err();
        assert!(err.contains("example.com"));
        assert!(err.to_lowercase().contains("duplicate"));
    }

    #[test]
    fn validate_rules_treats_wildcard_and_exact_as_distinct() {
        assert!(validate_rules(vec![
            rule("example.com", HostAction::Skip),
            rule("*.example.com", HostAction::Skip),
        ])
        .is_ok());
    }

    #[test]
    fn metrics_switch_is_on_and_documented_in_the_written_template() {
        let raw = template(&UiConfig::default()).unwrap();
        assert!(raw.contains("[metrics]\n# sample_device = true reads"));
        assert!(raw.contains("sample_device = true\n"));
        assert!(!parse("[metrics]\nsample_device = false").unwrap().metrics.sample_device);
        assert!(parse("").unwrap().metrics.sample_device);
    }

    #[test]
    fn proxy_defaults_in_written_template() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-proxy-tpl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let config = UiConfig::default();
        write_config(&dir, &config).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("[proxy]"));
        assert!(raw.contains(
            "# tls_bypass_hosts = CONNECT tunnels to these hosts are relayed without TLS"
        ));
        assert!(raw.contains("www.google.com"));
        assert!(raw.contains("connectivitycheck.gstatic.com"));
        assert!(raw.contains("play.googleapis.com"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn roundtrip_toml_with_window_section() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-window-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = UiConfig::default();
        config.window.sidebar_opacity = Some(72);
        config.window.main_pane_glass = Some(true);
        config.window.blur_radius = Some(40);
        write_config(&dir, &config).unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded, config);
        assert_eq!(loaded.window.sidebar_opacity, Some(72));
        assert_eq!(loaded.window.main_pane_glass, Some(true));
        assert_eq!(loaded.window.blur_radius, Some(40));
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("[window]"));
        assert!(raw.contains("sidebar_opacity = 72"));
        assert!(raw.contains("main_pane_glass = true"));
        assert!(raw.contains("blur_radius = 40"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn window_defaults_when_section_missing() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-window-def-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.window, WindowConfig::default());
        assert_eq!(loaded.window.sidebar_opacity, None);
        assert_eq!(loaded.window.main_pane_glass, None);
        assert_eq!(loaded.window.blur_radius, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn window_values_clamped_on_load() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-window-cl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            config_path(&dir),
            "[window]\nsidebar_opacity = 140\nblur_radius = 99\n",
        )
        .unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.window.sidebar_opacity, Some(100));
        assert_eq!(loaded.window.blur_radius, Some(64));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn window_override_doc_in_written_template() {
        let dir = std::env::temp_dir().join(format!("bh-cfg-window-doc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let config = UiConfig::default();
        write_config(&dir, &config).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("[window]"));
        assert!(raw.contains("# sidebar_opacity = 86"));
        assert!(!raw.contains("sidebar_opacity = 86\n"));
        let reloaded = load(&dir).unwrap();
        assert_eq!(reloaded, config);
        std::fs::remove_dir_all(&dir).ok();
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bh-cfg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const HAND_WRITTEN: &str = "# my notes\ntheme = \"carbon\" # keep dark\ncustom_key = 1\n\n[colors]\naccent = \"#22d3ee\"\n\n# local stack\n[routes]\nfiles = [] # none yet\n\n[mine]\nvalue = true\n";

    #[test]
    fn writing_keeps_comments_and_unknown_keys() {
        let dir = scratch("keep");
        std::fs::write(config_path(&dir), HAND_WRITTEN).unwrap();
        let mut config = load(&dir).unwrap();
        config.routes.files = vec!["/abs/routes.json".into()];
        write_config(&dir, &config).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert_eq!(
            raw,
            HAND_WRITTEN.replace("files = [] # none yet", "files = [\"/abs/routes.json\"] # none yet")
        );
        assert_eq!(load(&dir).unwrap(), config);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn writing_removes_unset_known_keys_and_adds_missing_sections() {
        let dir = scratch("unset");
        std::fs::write(config_path(&dir), "# top\n[colors]\naccent = \"#22d3ee\"\nextra = 2\n").unwrap();
        let mut config = load(&dir).unwrap();
        config.colors.accent = None;
        config.metro.capture = true;
        write_config(&dir, &config).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.starts_with("# top\n"), "{raw}");
        assert!(raw.contains("extra = 2"), "{raw}");
        assert!(!raw.contains("accent = \"#22d3ee\""), "{raw}");
        assert!(!raw.contains("theme"), "{raw}");
        assert_eq!(load(&dir).unwrap(), config);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn writing_never_overwrites_an_unparsable_file() {
        let dir = scratch("broken");
        std::fs::write(config_path(&dir), "theme = ").unwrap();
        assert!(write_config(&dir, &UiConfig::default()).is_err());
        assert_eq!(std::fs::read_to_string(config_path(&dir)).unwrap(), "theme = ");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn writing_keeps_symlinks_and_permissions_without_leftovers() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("link");
        let real = scratch("link-target").join("real.toml");
        std::fs::write(&real, "theme = \"carbon\"\n").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, config_path(&dir)).unwrap();
        let mut config = load(&dir).unwrap();
        config.theme = "paper".into();
        write_config(&dir, &config).unwrap();
        assert!(config_path(&dir).symlink_metadata().unwrap().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "theme = \"paper\"\n");
        assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(real.parent().unwrap()).unwrap().count(), 1);
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o400)).unwrap();
        config.theme = "carbon".into();
        assert!(write_config(&dir, &config).is_err());
        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(real.parent().unwrap()).ok();
    }

    #[test]
    fn concurrent_readers_never_see_a_partial_file() {
        let dir = scratch("atomic");
        let mut config = UiConfig::default();
        config.theme = "carbon".into();
        config.proxy.tls_bypass_hosts = (0..2000).map(|n| format!("host{n}.example.com")).collect();
        write_config(&dir, &config).unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut next = config.clone();
                for n in 0..200 {
                    next.ui_font_size = 10 + n % 8;
                    write_config(&dir, &next).unwrap();
                }
            });
            for _ in 0..400 {
                assert_eq!(load(&dir).unwrap().theme, "carbon");
            }
        });
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn concurrent_updates_are_not_lost() {
        let dir = scratch("update");
        load(&dir).unwrap();
        std::thread::scope(|scope| {
            for worker in 0..4 {
                let dir = &dir;
                scope.spawn(move || {
                    for n in 0..25 {
                        update(dir, |c| c.routes.files.push(format!("/r/{worker}-{n}.json"))).unwrap();
                    }
                });
            }
        });
        assert_eq!(load(&dir).unwrap().routes.files.len(), 100);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn section_headers_inside_values_do_not_corrupt_a_new_file() {
        let dir = scratch("header");
        let mut config = UiConfig::default();
        config.routes.files = vec!["/tmp/[window]/[routes]/a.json".into()];
        write_config(&dir, &config).unwrap();
        assert_eq!(load(&dir).unwrap(), config);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn screenmap_defaults_when_section_missing() {
        let dir = scratch("screenmap-default");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        let loaded = load(&dir).unwrap();
        assert_eq!(loaded.screenmap, bh_screenmap::Options::default());
        assert_eq!(loaded.screenmap.rule.signal_host, "api2.amplitude.com");
        assert!(loaded.screenmap.project.is_none());
        update(&dir, |c| c.routes.files.push("/r.json".into())).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(!raw.contains("screenmap"), "{raw}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn screenmap_section_reads_flat_keys_and_survives_rewrites() {
        let dir = scratch("screenmap-section");
        std::fs::create_dir_all(&dir).unwrap();
        let section = "[screenmap]\n# mine\napp = \"com.test.app\"\nproject = \"/work/app\"\nhosts = [\"api.test\"]\nname_field = \"props.screen\"\n";
        std::fs::write(config_path(&dir), section).unwrap();
        let loaded = load(&dir).unwrap().screenmap;
        assert_eq!(loaded.app, "com.test.app");
        assert_eq!(loaded.project.as_deref(), Some("/work/app"));
        assert_eq!(loaded.hosts, ["api.test"]);
        assert_eq!(loaded.rule.name_field, "props.screen");
        assert_eq!(loaded.rule.events, "events");
        update(&dir, |c| c.theme = "carbon".into()).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains(section), "{raw}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn screenmap_taps_default_on_and_can_be_turned_off() {
        let dir = scratch("screenmap-taps");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(config_path(&dir), "theme = \"carbon\"\n").unwrap();
        assert!(load(&dir).unwrap().screenmap.taps);
        std::fs::write(config_path(&dir), "[screenmap]\ntaps = false\n").unwrap();
        assert!(!load(&dir).unwrap().screenmap.taps);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn screenmap_is_documented_in_a_new_config_file() {
        let dir = scratch("screenmap-template");
        let config = UiConfig::default();
        write_config(&dir, &config).unwrap();
        let raw = std::fs::read_to_string(config_path(&dir)).unwrap();
        assert!(raw.contains("[screenmap]\n# screen map"), "{raw}");
        assert!(raw.contains("signal_host = \"api2.amplitude.com\""));
        assert!(raw.contains("taps = true"), "{raw}");
        assert_eq!(load(&dir).unwrap(), config);
        std::fs::remove_dir_all(&dir).ok();
    }
}
