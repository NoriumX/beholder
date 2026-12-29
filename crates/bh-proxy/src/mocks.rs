use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Mutex;

pub const MAX_MOCKS: usize = 100;
pub const MAX_BODY: usize = 1024 * 1024;
const MAX_REPLIES: usize = 20;
const MAX_DEVICES: usize = 50;
const MAX_NAME: usize = 128;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mock {
    pub id: String,
    pub method: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub query: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_contains: Option<String>,
    #[serde(default = "ok")]
    pub status: u16,
    #[serde(default)]
    pub body: Value,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lost: bool,
    #[serde(default, skip_serializing_if = "no_delay")]
    pub delay_ms: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub then: Vec<Reply>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    #[serde(default = "ok")]
    pub status: u16,
    #[serde(default)]
    pub body: Value,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lost: bool,
    #[serde(default, skip_serializing_if = "no_delay")]
    pub delay_ms: u32,
}

fn no_delay(ms: &u32) -> bool {
    *ms == 0
}

fn ok() -> u16 {
    200
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
struct MockFile {
    version: u32,
    mocks: Vec<Mock>,
}

#[derive(Debug)]
pub struct ActiveMock {
    pub mock: Mock,
    turns: Mutex<BTreeMap<String, u64>>,
}

impl ActiveMock {
    pub fn new(mock: Mock) -> Self {
        ActiveMock { mock, turns: Mutex::default() }
    }

    pub fn hits(&self) -> u64 {
        self.turns.lock().unwrap_or_else(|e| e.into_inner()).values().sum()
    }

    fn turn(&self, device: &str) -> usize {
        let mut turns = self.turns.lock().unwrap_or_else(|e| e.into_inner());
        let turn = turns.entry(device.to_string()).or_default();
        *turn += 1;
        *turn as usize - 1
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MockReply {
    pub id: String,
    pub status: u16,
    pub body: String,
    pub lost: bool,
    pub delay_ms: u32,
}

pub struct Ask<'a> {
    pub method: &'a str,
    pub host: &'a str,
    pub path: &'a str,
    pub query: &'a str,
    pub body: &'a [u8],
    pub device: &'a [String],
}

fn check_reply(status: u16, body: &Value) -> Result<(), String> {
    if !(200..=599).contains(&status) {
        return Err("status must be between 200 and 599".into());
    }
    if serde_json::to_string(body).map_or(true, |text| text.len() > MAX_BODY) {
        return Err("body must be JSON of at most 1 MiB".into());
    }
    Ok(())
}

impl Mock {
    pub fn validate(&self) -> Result<(), String> {
        let id = &self.id;
        if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            return Err("id must be 1 to 64 lowercase letters, digits or dashes".into());
        }
        if self.method.is_empty() || self.method.len() > 10 || !self.method.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err("method must be an HTTP method in uppercase, such as POST".into());
        }
        if !self.path.starts_with('/') || self.path.len() > 512 || self.path.contains('?') {
            return Err("path must start with / and carry no query, which goes in query, at most 512 characters; * matches any text".into());
        }
        if self.host.as_deref().is_some_and(|h| h.trim().is_empty() || h.len() > 255) {
            return Err("host must be a host name, or left out to match every host".into());
        }
        if self.body_contains.as_deref().is_some_and(|b| b.is_empty() || b.len() > 512) {
            return Err("body_contains must be 1 to 512 characters".into());
        }
        if self.query.len() > 20 || self.query.iter().any(|(k, v)| k.is_empty() || k.len() > 255 || v.len() > 512) {
            return Err("query must be at most 20 names with their exact value".into());
        }
        if self.devices.len() > MAX_DEVICES || self.devices.iter().any(|d| d.trim().is_empty() || d.len() > MAX_NAME) {
            return Err(format!("devices must be at most {MAX_DEVICES} emulator names or serials"));
        }
        if self.group.as_deref().is_some_and(|g| g.trim().is_empty() || g.len() > MAX_NAME) {
            return Err(format!("group must be 1 to {MAX_NAME} characters, or left out"));
        }
        if self.then.len() > MAX_REPLIES {
            return Err(format!("then holds at most {MAX_REPLIES} answers"));
        }
        if self.delay_ms > 60_000 || self.then.iter().any(|r| r.delay_ms > 60_000) {
            return Err("Use a delay from 0 to 60000 milliseconds".into());
        }
        check_reply(self.status, &self.body)?;
        self.then.iter().try_for_each(|r| check_reply(r.status, &r.body).map_err(|e| format!("then: {e}")))
    }

    fn matches(&self, ask: &Ask) -> bool {
        self.method.eq_ignore_ascii_case(ask.method)
            && (self.devices.is_empty() || self.devices.iter().any(|d| ask.device.contains(d)))
            && self.host.as_deref().is_none_or(|h| crate::host_matches(h, ask.host))
            && crate::guard::path_matches(&self.path.to_ascii_lowercase(), &ask.path.to_ascii_lowercase())
            && self.query.iter().all(|(k, v)| form_urlencoded::parse(ask.query.as_bytes()).any(|(name, value)| name == k.as_str() && value == v.as_str()))
            && self.body_contains.as_deref().is_none_or(|needle| ask.body.windows(needle.len()).any(|window| window == needle.as_bytes()))
    }

    fn detail(&self) -> (bool, bool, usize) {
        (!self.devices.is_empty(), self.body_contains.is_some(), self.query.len())
    }

    fn rivals(&self, other: &Mock) -> bool {
        let request = |m: &Mock| (m.method.clone(), m.path.to_ascii_lowercase(), m.query.clone(), m.host.as_deref().map(str::to_ascii_lowercase), m.body_contains.clone());
        self.id != other.id
            && request(self) == request(other)
            && (self.devices.is_empty() && other.devices.is_empty() || self.devices.iter().any(|d| other.devices.contains(d)))
    }
}

pub fn render(body: &Value, today: NaiveDate) -> String {
    let text = serde_json::to_string(body).unwrap_or_else(|_| "null".into());
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find("{{today") {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 7..];
        let date = tail.find("}}").and_then(|end| {
            let offset = &tail[..end];
            let days = match offset.as_bytes().first() {
                None => Some(0),
                Some(b'+' | b'-') if offset.len() <= 5 => offset.parse::<i64>().ok(),
                _ => None,
            }?;
            let date = if days < 0 {
                today.checked_sub_days(Days::new(days.unsigned_abs()))
            } else {
                today.checked_add_days(Days::new(days as u64))
            }?;
            Some((date, end))
        });
        match date {
            Some((date, end)) => {
                out.push_str(&date.format("%Y-%m-%d").to_string());
                rest = &tail[end + 2..];
            }
            None => {
                out.push_str("{{today");
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn put(mocks: &mut Vec<ActiveMock>, mock: Mock) -> Result<(), String> {
    mock.validate()?;
    let existing = mocks.iter().position(|m| m.mock.id == mock.id);
    if existing.is_none() && mocks.len() >= MAX_MOCKS {
        return Err(format!("at most {MAX_MOCKS} mocks; remove one first"));
    }
    if mock.enabled {
        turn_off_rivals(mocks, &mock);
    }
    match existing {
        Some(at) => {
            let old = &mut mocks[at].mock;
            if old.group != mock.group && *old == (Mock { group: old.group.clone(), ..mock.clone() }) {
                old.group = mock.group;
            } else {
                mocks[at] = ActiveMock::new(mock);
            }
        }
        None => mocks.push(ActiveMock::new(mock)),
    }
    Ok(())
}

fn turn_off_rivals(mocks: &mut [ActiveMock], mock: &Mock) {
    mocks.iter_mut().filter(|m| m.mock.rivals(mock)).for_each(|m| m.mock.enabled = false);
}

pub fn remove(mocks: &mut Vec<ActiveMock>, id: Option<&str>) -> usize {
    let before = mocks.len();
    mocks.retain(|m| id.is_some_and(|id| m.mock.id != id));
    before - mocks.len()
}

pub fn set_enabled(mocks: &mut [ActiveMock], id: &str, enabled: bool) -> Result<(), String> {
    let entry = mocks.iter_mut().find(|m| m.mock.id == id).ok_or("Unknown mock id")?;
    entry.mock.enabled = enabled;
    if enabled {
        entry.turns = Mutex::default();
        let mock = entry.mock.clone();
        turn_off_rivals(mocks, &mock);
    }
    Ok(())
}

pub fn load(path: &std::path::Path) -> Vec<ActiveMock> {
    let Some(file) = std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str::<MockFile>(&text).ok()) else {
        return Vec::new();
    };
    let mut mocks = Vec::new();
    for mock in file.mocks {
        let _ = put(&mut mocks, mock);
    }
    mocks
}

pub fn save(path: &std::path::Path, mocks: &[ActiveMock]) -> Result<(), String> {
    let file = MockFile { version: 1, mocks: mocks.iter().map(|m| m.mock.clone()).collect() };
    let text = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text)
        .and_then(|_| std::fs::rename(&temporary, path))
        .map_err(|e| format!("could not save {}: {e}", path.display()))
}

pub fn list(mocks: &[ActiveMock]) -> Value {
    mocks
        .iter()
        .filter_map(|m| {
            let mut entry = serde_json::to_value(&m.mock).ok()?;
            entry["hits"] = m.hits().into();
            Some(entry)
        })
        .collect()
}

pub fn reply(mocks: &[ActiveMock], ask: &Ask, today: NaiveDate) -> Option<MockReply> {
    let entry = mocks.iter()
        .filter(|m| m.mock.enabled && m.mock.matches(ask))
        .min_by_key(|m| std::cmp::Reverse(m.mock.detail()))?;
    let mock = &entry.mock;
    let turn = entry.turn(ask.device.first().map_or("", String::as_str));
    let later = turn.checked_sub(1).and_then(|n| mock.then.get(n).or(mock.then.last()));
    let (status, body, lost) = later.map_or((mock.status, &mock.body, mock.lost), |r| (r.status, &r.body, r.lost));
    let delay_ms = later.map_or(mock.delay_ms, |r| r.delay_ms);
    Some(MockReply { id: mock.id.clone(), status, body: render(body, today), lost, delay_ms })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mock(id: &str, path: &str, body_contains: Option<&str>) -> Mock {
        Mock {
            id: id.into(),
            method: "POST".into(),
            path: path.into(),
            query: BTreeMap::new(),
            host: None,
            body_contains: body_contains.map(String::from),
            status: 200,
            body: json!({"from": id}),
            lost: false,
            delay_ms: 0,
            then: Vec::new(),
            devices: Vec::new(),
            group: None,
            enabled: true,
        }
    }

    fn reply(mocks: &[ActiveMock], method: &str, host: &str, path: &str, body: &[u8], today: NaiveDate) -> Option<MockReply> {
        super::reply(mocks, &Ask { method, host, path, query: "", body, device: &[] }, today)
    }

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
    }

    #[test]
    fn delays_are_bounded_and_can_end_on_retry() {
        let delayed = |ms| serde_json::from_value::<Mock>(json!({"id":"slow","method":"GET","path":"/items",
            "delay_ms":ms, "lost":true, "then":[{"status":200,"delay_ms":1}]})).unwrap();
        assert!(delayed(60001).validate().is_err());
        let mocks = [ActiveMock::new(delayed(500))];
        let next = || reply(&mocks, "GET", "example.test", "/items", b"", day()).unwrap();
        let first = next();
        assert!(first.lost);
        assert_eq!(first.delay_ms,500);
        assert_eq!(next().delay_ms,1);
    }

    #[test]
    fn replaces_relative_dates_and_keeps_unknown_placeholders() {
        let body = json!({"a":"{{today}}","b":"{{today+1}}T00:00:00","c":"{{today-31}}","d":"{{today+x}}","e":"{{todays}}","f":"{{today"});
        assert_eq!(
            render(&body, day()),
            r#"{"a":"2026-12-31","b":"2027-01-01T00:00:00","c":"2026-11-30","d":"{{today+x}}","e":"{{todays}}","f":"{{today"}"#
        );
    }

    #[test]
    fn prefers_the_mock_that_names_the_body_and_counts_hits() {
        let mut mocks = Vec::new();
        put(&mut mocks, mock("any", "/v1/orders/*", None)).unwrap();
        put(&mut mocks, mock("one", "/v1/orders/getOrderTracking", Some("7110312371"))).unwrap();
        let ask = |body: &str| reply(&mocks, "post", "qa.example.com", "/V1/Orders/getOrderTracking", body.as_bytes(), day()).map(|r| r.id);
        assert_eq!(ask(r#"{"client":"7110312371"}"#).as_deref(), Some("one"));
        assert_eq!(ask(r#"{"client":"1"}"#).as_deref(), Some("any"));
        assert_eq!(reply(&mocks, "GET", "h", "/v1/orders/x", b"", day()), None);
        assert_eq!(reply(&mocks, "POST", "h", "/v2/orders/x", b"", day()), None);
        assert_eq!(list(&mocks)[0]["hits"], 1);
        assert_eq!(list(&mocks)[1]["hits"], 1);
        assert_eq!(list(&mocks)[1]["body_contains"], "7110312371");
    }

    #[test]
    fn matches_the_host_when_one_is_given() {
        let mut mocks = Vec::new();
        put(&mut mocks, Mock { host: Some("*.example.com".into()), ..mock("scoped", "/a", None) }).unwrap();
        assert!(reply(&mocks, "POST", "qa.example.com", "/a", b"", day()).is_some());
        assert!(reply(&mocks, "POST", "other.test", "/a", b"", day()).is_none());
    }

    #[test]
    fn put_replaces_by_id_resets_hits_and_enforces_the_limit() {
        let mut mocks = Vec::new();
        put(&mut mocks, mock("a", "/a", None)).unwrap();
        reply(&mocks, "POST", "h", "/a", b"", day()).unwrap();
        put(&mut mocks, Mock { status: 404, ..mock("a", "/a", None) }).unwrap();
        assert_eq!(mocks.len(), 1);
        assert_eq!(list(&mocks)[0]["hits"], 0);
        assert_eq!(reply(&mocks, "POST", "h", "/a", b"", day()).unwrap().status, 404);
        for n in 1..MAX_MOCKS {
            put(&mut mocks, mock(&format!("m{n}"), "/m", None)).unwrap();
        }
        assert!(put(&mut mocks, mock("extra", "/m", None)).unwrap_err().contains("at most 100"));
        put(&mut mocks, mock("a", "/b", None)).unwrap();
        assert_eq!(remove(&mut mocks, Some("a")), 1);
        assert_eq!(remove(&mut mocks, Some("a")), 0);
        assert_eq!(remove(&mut mocks, None), MAX_MOCKS - 1);
    }

    #[test]
    fn a_disabled_mock_does_not_answer_and_the_file_keeps_its_state() {
        let path = std::env::temp_dir().join(format!("beholder-mocks-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert!(load(&path).is_empty());
        let mut mocks = Vec::new();
        put(&mut mocks, mock("a", "/a", None)).unwrap();
        put(&mut mocks, mock("b", "/b", None)).unwrap();
        set_enabled(&mut mocks, "a", false).unwrap();
        assert!(set_enabled(&mut mocks, "missing", false).is_err());
        assert!(reply(&mocks, "POST", "h", "/a", b"", day()).is_none());
        reply(&mocks, "POST", "h", "/b", b"", day()).unwrap();
        save(&path, &mocks).unwrap();

        let mut loaded = load(&path);
        assert_eq!(list(&loaded), json!([
            {"id":"a","method":"POST","path":"/a","status":200,"body":{"from":"a"},"enabled":false,"hits":0},
            {"id":"b","method":"POST","path":"/b","status":200,"body":{"from":"b"},"enabled":true,"hits":0},
        ]));
        set_enabled(&mut loaded, "a", true).unwrap();
        assert!(reply(&loaded, "POST", "h", "/a", b"", day()).is_some());

        std::fs::write(&path, r#"{"version":1,"mocks":[{"id":"BAD","method":"POST","path":"/a"},{"id":"ok","method":"GET","path":"/a"}]}"#).unwrap();
        assert_eq!(load(&path).len(), 1);
        std::fs::write(&path, "not json").unwrap();
        assert!(load(&path).is_empty());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn rejects_malformed_mocks() {
        let base = mock("a", "/a", None);
        let bad = [
            Mock { id: "A b".into(), ..base.clone() },
            Mock { id: String::new(), ..base.clone() },
            Mock { method: "post".into(), ..base.clone() },
            Mock { path: "a".into(), ..base.clone() },
            Mock { path: "/a?x=1".into(), ..base.clone() },
            Mock { host: Some(" ".into()), ..base.clone() },
            Mock { body_contains: Some(String::new()), ..base.clone() },
            Mock { status: 101, ..base.clone() },
            Mock { devices: vec![" ".into()], ..base.clone() },
            Mock { group: Some(String::new()), ..base.clone() },
            Mock { body: json!("x".repeat(MAX_BODY)), ..base.clone() },
            Mock { query: [(String::new(), "1".to_string())].into(), ..base.clone() },
            Mock { then: vec![Reply { status: 99, body: Value::Null, lost: false, delay_ms: 0 }], ..base.clone() },
            Mock { then: vec![Reply { status: 200, body: Value::Null, lost: false, delay_ms: 0 }; MAX_REPLIES + 1], ..base.clone() },
        ];
        for mock in bad {
            assert!(put(&mut Vec::new(), mock.clone()).is_err(), "{mock:?}");
        }
        assert!(base.validate().is_ok());
    }

    #[test]
    fn tells_requests_apart_by_query() {
        let mut mocks = Vec::new();
        let with = |id: &str, pairs: &[(&str, &str)]| Mock {
            query: pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            ..mock(id, "/orders", None)
        };
        put(&mut mocks, with("any", &[])).unwrap();
        put(&mut mocks, with("page", &[("page", "2")])).unwrap();
        put(&mut mocks, with("client", &[("page", "2"), ("client", "Ana Ruiz")])).unwrap();
        let ask = |query: &str| super::reply(&mocks, &Ask { method: "POST", host: "h", path: "/orders", query, body: b"", device: &[] }, day()).unwrap().id;
        assert_eq!(ask(""), "any");
        assert_eq!(ask("page=22"), "any");
        assert_eq!(ask("size=5&page=2"), "page");
        assert_eq!(ask("client=Ana%20Ruiz&page=2"), "client");
        assert_eq!(ask("client=Ana+Ruiz&page=2"), "client");
    }

    #[test]
    fn answers_in_order_and_repeats_the_last_one() {
        let recovers: Mock = serde_json::from_value(json!({
            "id":"a","method":"POST","path":"/a","status":500,"body":{},
            "then":[{"lost":true},{"body":{"day":"{{today}}"}}]
        })).unwrap();
        let mut mocks = Vec::new();
        put(&mut mocks, recovers).unwrap();
        let ask = || reply(&mocks, "POST", "h", "/a", b"", day()).map(|r| (r.status, r.lost, r.body)).unwrap();
        assert_eq!(ask(), (500, false, "{}".into()));
        assert_eq!(ask(), (200, true, "null".into()));
        let healthy = (200, false, r#"{"day":"2026-12-31"}"#.to_string());
        assert_eq!(ask(), healthy);
        assert_eq!(ask(), healthy);
        assert_eq!(list(&mocks)[0]["then"][0], json!({"status":200,"body":null,"lost":true}));
    }

    #[test]
    fn reads_the_documented_json_shape() {
        let mock: Mock = serde_json::from_value(json!({"id":"a","method":"POST","path":"/a","body_contains":"x","body":{"ok":true}})).unwrap();
        assert_eq!((mock.status, mock.enabled, mock.body_contains.as_deref()), (200, true, Some("x")));
        assert!(serde_json::from_value::<Mock>(json!({"id":"a","method":"POST","path":"/a","extra":1})).is_err());
    }

    #[test]
    fn turning_a_mock_on_starts_its_answers_again() {
        let failing = Mock { status: 500, then: vec![Reply { status: 200, body: Value::Null, lost: false, delay_ms: 0 }], ..mock("a", "/a", None) };
        let mut mocks = Vec::new();
        put(&mut mocks, failing).unwrap();
        let ask = |mocks: &[ActiveMock]| reply(mocks, "POST", "x", "/a", b"", NaiveDate::default()).unwrap().status;
        assert_eq!((ask(&mocks), ask(&mocks), ask(&mocks)), (500, 200, 200));
        set_enabled(&mut mocks, "a", false).unwrap();
        set_enabled(&mut mocks, "a", true).unwrap();
        assert_eq!((ask(&mocks), ask(&mocks)), (500, 200));
    }

    fn ask_on(mocks: &[ActiveMock], device: &[&str]) -> Option<(String, u16)> {
        let device: Vec<String> = device.iter().map(|d| d.to_string()).collect();
        super::reply(mocks, &Ask { method: "POST", host: "h", path: "/a", query: "", body: b"", device: &device }, day()).map(|r| (r.id, r.status))
    }

    #[test]
    fn a_device_gets_its_own_mock_before_the_one_for_all() {
        let mut mocks = Vec::new();
        put(&mut mocks, mock("all", "/a", None)).unwrap();
        put(&mut mocks, Mock { devices: vec!["Pixel_9".into(), "ABC123".into()], ..mock("some", "/a", None) }).unwrap();
        let id = |device: &[&str]| ask_on(&mocks, device).unwrap().0;
        assert_eq!(id(&["emulator-5554", "Pixel_9"]), "some");
        assert_eq!(id(&["ABC123"]), "some");
        assert_eq!(id(&["emulator-5556", "Pixel_10"]), "all");
        assert_eq!(id(&[]), "all");
    }

    #[test]
    fn each_device_goes_through_the_answers_on_its_own() {
        let mut mocks = Vec::new();
        put(&mut mocks, Mock { status: 500, then: vec![Reply { status: 200, body: Value::Null, lost: false, delay_ms: 0 }], ..mock("a", "/a", None) }).unwrap();
        let status = |device: &str| ask_on(&mocks, &[device]).unwrap().1;
        assert_eq!((status("one"), status("two"), status("one"), status("two")), (500, 500, 200, 200));
        assert_eq!(mocks[0].hits(), 4);
    }

    #[test]
    fn turning_one_on_turns_off_the_other_for_the_same_request() {
        let mut mocks = Vec::new();
        let on = |mocks: &[ActiveMock]| mocks.iter().filter(|m| m.mock.enabled).map(|m| m.mock.id.clone()).collect::<Vec<_>>();
        for (id, devices) in [("a", &[][..]), ("b", &[]), ("phone", &["one", "two"]), ("tablet", &["three"])] {
            put(&mut mocks, Mock { devices: devices.iter().map(|d| d.to_string()).collect(), ..mock(id, "/a", None) }).unwrap();
        }
        assert_eq!(on(&mocks), ["b", "phone", "tablet"]);
        set_enabled(&mut mocks, "a", true).unwrap();
        assert_eq!(on(&mocks), ["a", "phone", "tablet"]);
        put(&mut mocks, Mock { devices: vec!["two".into()], ..mock("other", "/A", None) }).unwrap();
        assert_eq!(on(&mocks), ["a", "tablet", "other"]);
        put(&mut mocks, Mock { enabled: false, ..mock("draft", "/a", None) }).unwrap();
        assert_eq!(on(&mocks), ["a", "tablet", "other"]);
    }

    #[test]
    fn moving_to_a_group_keeps_the_count() {
        let mut mocks = Vec::new();
        put(&mut mocks, mock("a", "/a", None)).unwrap();
        ask_on(&mocks, &[]).unwrap();
        put(&mut mocks, Mock { group: Some("No orders".into()), ..mock("a", "/a", None) }).unwrap();
        assert_eq!((mocks[0].hits(), mocks[0].mock.group.as_deref()), (1, Some("No orders")));
        put(&mut mocks, Mock { group: Some("No orders".into()), ..mock("a", "/a", None) }).unwrap();
        assert_eq!(mocks[0].hits(), 0);
    }
}
