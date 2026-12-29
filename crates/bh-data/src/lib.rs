use bh_proxy::Mock;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

mod edit;
pub use edit::{create_state, delete_state, remove_answer, save_answer, save_hosts};

pub const BASE: &str = "base";

fn no_delay(ms: &u32) -> bool {
    *ms == 0
}

fn ok() -> u16 {
    200
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    #[serde(default = "ok")]
    pub status: u16,
    #[serde(default)]
    pub json: String,
    #[serde(default)]
    pub lost: bool,
    #[serde(default, skip_serializing_if = "no_delay")]
    pub delay_ms: u32,
    #[serde(default)]
    pub base: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Entry {
    id: String,
    method: Option<String>,
    path: Option<String>,
    query: Option<BTreeMap<String, String>>,
    host: Option<String>,
    body_contains: Option<String>,
    status: Option<u16>,
    json: Option<String>,
    lost: Option<bool>,
    delay_ms: Option<u32>,
    then: Option<Vec<Reply>>,
    enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub id: String,
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub query: BTreeMap<String, String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub body_contains: Option<String>,
    #[serde(default = "ok")]
    pub status: u16,
    #[serde(default)]
    pub json: String,
    #[serde(default)]
    pub lost: bool,
    #[serde(default, skip_serializing_if = "no_delay")]
    pub delay_ms: u32,
    #[serde(default)]
    pub then: Vec<Reply>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct BaseFile {
    hosts: Vec<String>,
    answers: Vec<Entry>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct StateFile {
    title: String,
    about: String,
    group: String,
    answers: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct State {
    pub name: String,
    pub title: String,
    pub about: String,
    pub group: String,
    pub changes: Vec<Answer>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub file: String,
    pub error: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Data {
    pub exists: bool,
    pub hosts: Vec<String>,
    pub base: Vec<Answer>,
    pub states: Vec<State>,
    pub problems: Vec<Problem>,
}

fn valid_name(name: &str) -> Result<(), String> {
    let safe = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if name.is_empty() || name.len() > 64 || name == BASE || name.starts_with('-') || !name.chars().all(safe) {
        return Err(format!("invalid state name: {name:?}"));
    }
    Ok(())
}

fn file_of(state: Option<&str>) -> Result<String, String> {
    match state {
        None => Ok("data/base.toml".into()),
        Some(name) => valid_name(name).map(|_| format!("data/states/{name}.toml")),
    }
}

fn read<T: serde::de::DeserializeOwned>(dir: &Path, file: &str) -> Result<T, String> {
    let text = std::fs::read_to_string(dir.join(file)).map_err(|e| e.to_string())?;
    toml::from_str(&text).map_err(|e| e.to_string())
}

fn body(json: &str) -> Result<Value, String> {
    if json.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(json).map_err(|e| format!("json: {e}"))
}

impl Entry {
    fn over(self, base: Option<&Answer>) -> Result<Answer, String> {
        let replies = self.status.is_some() || self.json.is_some() || self.lost.is_some() || self.then.is_some();
        let missing = |field: &str| format!("needs {field}, because the base has no answer with this id");
        let mut answer = match base {
            Some(base) => base.clone(),
            None => Answer {
                id: self.id,
                method: self.method.clone().ok_or_else(|| missing("method"))?,
                path: self.path.clone().ok_or_else(|| missing("path"))?,
                query: BTreeMap::new(),
                host: None,
                body_contains: None,
                status: 200,
                json: String::new(),
                lost: false,
                delay_ms: 0,
                then: Vec::new(),
                enabled: true,
            },
        };
        if let Some(method) = self.method {
            answer.method = method;
        }
        if let Some(path) = self.path {
            answer.path = path;
        }
        if let Some(query) = self.query {
            answer.query = query;
        }
        answer.host = self.host.or(answer.host);
        answer.body_contains = self.body_contains.or(answer.body_contains);
        answer.enabled = self.enabled.unwrap_or(answer.enabled);
        if replies {
            answer.status = self.status.unwrap_or(200);
            answer.json = self.json.unwrap_or_default();
            answer.lost = self.lost.unwrap_or(false);
            answer.then = self.then.unwrap_or_default();
            answer.delay_ms = 0;
        }
        if let Some(delay) = self.delay_ms {
            answer.delay_ms = delay;
        }
        Ok(answer)
    }
}

impl Answer {
    pub fn mock(&self, base: Option<&Answer>) -> Result<Mock, String> {
        let mut then = Vec::new();
        for reply in &self.then {
            if !reply.base {
                then.push(bh_proxy::Reply { status: reply.status, body: body(&reply.json)?, lost: reply.lost, delay_ms: reply.delay_ms });
                continue;
            }
            let base = base.ok_or("then: base = true only works in a state, for an id that the base answers")?;
            let mock = base.mock(None)?;
            then.push(bh_proxy::Reply { status: mock.status, body: mock.body, lost: mock.lost, delay_ms: mock.delay_ms });
            then.extend(mock.then);
        }
        let mock = Mock {
            id: self.id.clone(),
            method: self.method.clone(),
            path: self.path.clone(),
            query: self.query.clone(),
            host: self.host.clone(),
            body_contains: self.body_contains.clone(),
            status: self.status,
            body: body(&self.json)?,
            lost: self.lost,
            delay_ms: self.delay_ms,
            then,
            devices: Vec::new(),
            group: None,
            enabled: self.enabled,
        };
        mock.validate()?;
        Ok(mock)
    }
}

fn text(body: &Value) -> String {
    serde_json::to_string_pretty(body).unwrap_or_default()
}

impl From<&Mock> for Answer {
    fn from(mock: &Mock) -> Self {
        let reply = |r: &bh_proxy::Reply| Reply { status: r.status, json: text(&r.body), lost: r.lost, delay_ms: r.delay_ms, base: false };
        Answer {
            id: mock.id.clone(),
            method: mock.method.clone(),
            path: mock.path.clone(),
            query: mock.query.clone(),
            host: mock.host.clone(),
            body_contains: mock.body_contains.clone(),
            status: mock.status,
            json: text(&mock.body),
            lost: mock.lost,
            delay_ms: mock.delay_ms,
            then: mock.then.iter().map(reply).collect(),
            enabled: mock.enabled,
        }
    }
}

fn answers(entries: Vec<Entry>, base: &[Answer]) -> Result<Vec<Answer>, String> {
    let mut seen = BTreeSet::new();
    entries
        .into_iter()
        .map(|entry| {
            let id = entry.id.clone();
            if !seen.insert(id.clone()) {
                return Err(format!("{id}: this id is used twice"));
            }
            let under = base.iter().find(|a| a.id == id);
            let answer = entry.over(under).map_err(|e| format!("{id}: {e}"))?;
            answer.mock(under).map_err(|e| format!("{id}: {e}"))?;
            Ok(answer)
        })
        .collect()
}

fn load_base(dir: &Path) -> Result<(Vec<String>, Vec<Answer>), String> {
    let file: BaseFile = read(dir, "data/base.toml")?;
    Ok((file.hosts, answers(file.answers, &[])?))
}

fn load_state(dir: &Path, name: &str, base: &[Answer]) -> Result<State, String> {
    valid_name(name)?;
    let file: StateFile = read(dir, &file_of(Some(name))?)?;
    Ok(State {
        name: name.into(),
        title: if file.title.is_empty() { name.into() } else { file.title },
        about: file.about,
        group: file.group,
        changes: answers(file.answers, base)?,
    })
}

fn state_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("data/states"))
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    files.retain(|path| path.extension().is_some_and(|ext| ext == "toml"));
    files.sort();
    files
}

pub fn load(dir: &Path) -> Data {
    if !dir.join("data/base.toml").is_file() {
        return Data::default();
    }
    let mut data = Data { exists: true, ..Default::default() };
    match load_base(dir) {
        Ok((hosts, base)) => (data.hosts, data.base) = (hosts, base),
        Err(error) => {
            data.problems.push(Problem { file: "data/base.toml".into(), error });
            return data;
        }
    }
    for path in state_files(dir) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        match load_state(dir, &name, &data.base) {
            Ok(state) => data.states.push(state),
            Err(error) => data.problems.push(Problem { file: format!("data/states/{name}.toml"), error }),
        }
    }
    data
}

pub fn resolve(dir: &Path, state: Option<&str>) -> Result<(Vec<String>, Vec<Mock>), String> {
    let (hosts, base) = load_base(dir).map_err(|e| format!("data/base.toml: {e}"))?;
    let changes = match state {
        Some(name) => load_state(dir, name, &base).map_err(|e| format!("data/states/{name}.toml: {e}"))?.changes,
        None => Vec::new(),
    };
    let find = |list: &[Answer], id: &str| list.iter().find(|a| a.id == id).cloned();
    let kept = base.iter().map(|answer| find(&changes, &answer.id).unwrap_or_else(|| answer.clone()));
    let added = changes.iter().filter(|c| find(&base, &c.id).is_none()).cloned();
    let mocks = kept.chain(added).map(|a| a.mock(find(&base, &a.id).as_ref())).collect::<Result<_, _>>()?;
    Ok((hosts, mocks))
}

#[cfg(test)]
mod tests;
