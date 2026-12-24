use crate::mocks::{self, ActiveMock, Ask, Mock, MockReply};
use chrono::NaiveDate;
use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

const MAX_UNKNOWN: usize = 200;

#[derive(Debug)]
struct Active {
    name: String,
    hosts: Vec<String>,
    mocks: Vec<ActiveMock>,
    unknown: BTreeSet<Unknown>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct Unknown {
    pub method: String,
    pub host: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DataReport {
    pub name: String,
    pub unknown: Vec<Unknown>,
    pub unused: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Answer {
    Reply(MockReply),
    Pass,
    Unknown,
}

#[derive(Debug, Default)]
pub struct DataSession {
    active: Mutex<Option<Active>>,
}

impl Active {
    fn new(name: &str, hosts: Vec<String>, answers: Vec<Mock>) -> Result<Self, String> {
        if hosts.is_empty() || hosts.iter().any(|h| h.trim().is_empty()) {
            return Err("name at least one host that this data answers for".into());
        }
        let mut ids = HashSet::new();
        for mock in &answers {
            mock.validate().map_err(|e| format!("{}: {e}", mock.id))?;
            if !ids.insert(mock.id.as_str()) {
                return Err(format!("{}: this id is used twice", mock.id));
            }
        }
        let mocks = answers.into_iter().map(|mock| ActiveMock { mock, hits: AtomicU64::new(0) }).collect();
        Ok(Active { name: name.into(), hosts, mocks, unknown: BTreeSet::new() })
    }

    fn covers(&self, host: &str) -> bool {
        self.hosts.iter().any(|pattern| crate::host_matches(pattern, host))
    }

    fn note(&mut self, method: &str, host: &str, path: &str) {
        if self.unknown.len() < MAX_UNKNOWN {
            self.unknown.insert(Unknown { method: method.into(), host: host.into(), path: path.into() });
        }
    }

    fn report(&self) -> DataReport {
        DataReport {
            name: self.name.clone(),
            unknown: self.unknown.iter().cloned().collect(),
            unused: self.mocks.iter()
                .filter(|m| m.mock.enabled && m.hits.load(Ordering::Relaxed) == 0)
                .map(|m| m.mock.id.clone())
                .collect(),
        }
    }
}

impl DataSession {
    fn lock(&self) -> MutexGuard<'_, Option<Active>> {
        self.active.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn load(&self, name: &str, hosts: Vec<String>, answers: Vec<Mock>) -> Result<(), String> {
        *self.lock() = Some(Active::new(name, hosts, answers)?);
        Ok(())
    }

    pub fn update(&self, hosts: Vec<String>, answers: Vec<Mock>) -> Result<(), String> {
        let mut guard = self.lock();
        let Some(old) = guard.as_mut() else { return Ok(()) };
        let mut next = Active::new(&old.name, hosts, answers)?;
        for entry in &mut next.mocks {
            if let Some(same) = old.mocks.iter().find(|m| m.mock == entry.mock) {
                entry.hits = AtomicU64::new(same.hits.load(Ordering::Relaxed));
            }
        }
        next.unknown = std::mem::take(&mut old.unknown);
        next.unknown.retain(|u| !next.mocks.iter().any(|m| m.mock.enabled && m.mock.names(&u.method, &u.host, &u.path)));
        *old = next;
        Ok(())
    }

    pub fn holds(&self, hosts: &[String], answers: &[Mock]) -> bool {
        self.lock().as_ref().is_some_and(|a| a.hosts == hosts && a.mocks.iter().map(|m| &m.mock).eq(answers))
    }

    pub fn report(&self) -> Option<DataReport> {
        self.lock().as_ref().map(Active::report)
    }

    pub fn clear(&self) -> Option<DataReport> {
        self.lock().take().map(|active| active.report())
    }

    pub(crate) fn refuse_hidden(&self, host: &str) -> bool {
        let mut guard = self.lock();
        let Some(active) = guard.as_mut().filter(|active| active.covers(host)) else { return false };
        active.note("CONNECT", host, "");
        true
    }

    pub(crate) fn answer(&self, ask: &Ask, websocket: bool, routed: bool, today: NaiveDate) -> Option<Answer> {
        let mut guard = self.lock();
        let active = guard.as_mut()?;
        if !active.covers(ask.host) {
            return Some(Answer::Pass);
        }
        if !websocket {
            if let Some(reply) = mocks::reply(&active.mocks, ask, today) {
                return Some(Answer::Reply(reply));
            }
        }
        if routed {
            return Some(Answer::Pass);
        }
        active.note(ask.method, ask.host, ask.path);
        Some(Answer::Unknown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn answers() -> Vec<Mock> {
        serde_json::from_value(json!([
            {"id":"client","method":"GET","path":"/v1/client","body":{"debt":0}},
            {"id":"orders","method":"GET","path":"/v1/orders","body":[]},
        ])).unwrap()
    }

    fn loaded() -> DataSession {
        let session = DataSession::default();
        session.load("base", vec!["qa.example.test".into()], answers()).unwrap();
        session
    }

    fn ask<'a>(host: &'a str, path: &'a str) -> Ask<'a> {
        Ask { method: "GET", host, path, query: "", body: b"" }
    }

    fn unknown(method: &str, path: &str) -> Unknown {
        Unknown { method: method.into(), host: "qa.example.test".into(), path: path.into() }
    }

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 24).unwrap()
    }

    #[test]
    fn only_decides_for_the_hosts_it_names() {
        assert_eq!(DataSession::default().answer(&ask("qa.example.test", "/v1/client"), false, false, day()), None);
        let session = loaded();
        assert_eq!(session.answer(&ask("maps.example.org", "/v1/client"), false, false, day()), Some(Answer::Pass));
        assert!(!session.refuse_hidden("maps.example.org"));
        assert_eq!(session.report().unwrap().unknown, vec![]);
    }

    #[test]
    fn answers_first_then_local_routes_then_notes_what_nobody_declared() {
        let session = loaded();
        let reply = session.answer(&ask("qa.example.test", "/v1/client"), false, true, day());
        assert!(matches!(reply, Some(Answer::Reply(r)) if r.id == "client"));
        assert_eq!(session.answer(&ask("qa.example.test", "/v1/local"), false, true, day()), Some(Answer::Pass));
        assert_eq!(session.answer(&ask("qa.example.test", "/v1/price"), false, false, day()), Some(Answer::Unknown));
        assert_eq!(session.answer(&ask("qa.example.test", "/v1/price"), false, false, day()), Some(Answer::Unknown));
        assert_eq!(session.answer(&ask("qa.example.test", "/v1/client"), true, false, day()), Some(Answer::Unknown));
        assert!(session.refuse_hidden("qa.example.test"));
        assert_eq!(session.clear().unwrap(), DataReport {
            name: "base".into(),
            unknown: vec![unknown("CONNECT", ""), unknown("GET", "/v1/client"), unknown("GET", "/v1/price")],
            unused: vec!["orders".into()],
        });
        assert_eq!(session.report(), None);
    }

    #[test]
    fn a_failed_load_keeps_the_previous_data() {
        let session = loaded();
        let twice = [answers(), answers()].concat();
        assert_eq!(session.load("x", vec!["a.test".into()], twice).unwrap_err(), "client: this id is used twice");
        assert!(session.load("x", vec![], answers()).is_err());
        assert!(session.load("x", vec![" ".into()], answers()).is_err());
        let bad = vec![Mock { status: 101, ..answers().remove(0) }];
        assert!(session.load("x", vec!["a.test".into()], bad).unwrap_err().starts_with("client: status"));
        assert_eq!(session.report().unwrap().name, "base");
    }

    #[test]
    fn loading_again_starts_the_counters_over() {
        let session = loaded();
        session.answer(&ask("qa.example.test", "/v1/client"), false, false, day());
        session.answer(&ask("qa.example.test", "/v1/price"), false, false, day());
        session.load("next", vec!["qa.example.test".into()], answers()).unwrap();
        let report = session.report().unwrap();
        assert_eq!((report.name.as_str(), report.unknown.len(), report.unused.len()), ("next", 0, 2));
    }

    #[test]
    fn an_edit_keeps_the_progress_of_the_answers_it_does_not_touch() {
        let session = DataSession::default();
        session.update(vec!["qa.example.test".into()], answers()).unwrap();
        assert_eq!(session.report(), None);
        let mut list = answers();
        list[0].then = vec![mocks::Reply { status: 200, body: json!("second"), lost: false }];
        session.load("base", vec!["qa.example.test".into()], list.clone()).unwrap();
        for path in ["/v1/client", "/v1/orders", "/v1/price", "/v1/stock"] {
            session.answer(&ask("qa.example.test", path), false, false, day());
        }
        assert!(session.holds(&["qa.example.test".into()], &list));
        list[1].body = json!([1]);
        assert!(!session.holds(&["qa.example.test".into()], &list));
        list.push(Mock { id: "price".into(), path: "/v1/price".into(), ..list[1].clone() });
        session.update(vec!["qa.example.test".into()], list).unwrap();
        let report = session.report().unwrap();
        assert_eq!(report.unknown, [unknown("GET", "/v1/stock")]);
        assert_eq!(report.unused, ["orders", "price"]);
        let next = session.answer(&ask("qa.example.test", "/v1/client"), false, false, day());
        assert!(matches!(next, Some(Answer::Reply(r)) if r.body == r#""second""#));
    }
}
