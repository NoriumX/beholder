use crate::mocks::{self, ActiveMock, Ask, Mock, MockReply};
use chrono::NaiveDate;
use std::collections::{BTreeSet, HashSet};
use std::sync::{Mutex, MutexGuard};

const MAX_UNKNOWN: usize = 200;

#[derive(Debug)]
struct Active {
    name: String,
    hosts: Vec<String>,
    mocks: Vec<ActiveMock>,
    unknown: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DataReport {
    pub name: String,
    pub unknown: Vec<String>,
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
    fn covers(&self, host: &str) -> bool {
        self.hosts.iter().any(|pattern| crate::host_matches(pattern, host))
    }

    fn note(&mut self, line: String) {
        if self.unknown.len() < MAX_UNKNOWN {
            self.unknown.insert(line);
        }
    }

    fn report(&self) -> DataReport {
        DataReport {
            name: self.name.clone(),
            unknown: self.unknown.iter().cloned().collect(),
            unused: self.mocks.iter()
                .filter(|m| m.mock.enabled && m.hits() == 0)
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
        if hosts.is_empty() || hosts.iter().any(|h| h.trim().is_empty()) {
            return Err("name at least one host that this data answers for".into());
        }
        self.start(name, hosts, answers)
    }

    pub fn only(&self, name: &str, answers: Vec<Mock>) -> Result<(), String> {
        self.start(name, Vec::new(), answers)
    }

    fn start(&self, name: &str, hosts: Vec<String>, answers: Vec<Mock>) -> Result<(), String> {
        let mut ids = HashSet::new();
        for mock in &answers {
            mock.validate().map_err(|e| format!("{}: {e}", mock.id))?;
            if !ids.insert(mock.id.as_str()) {
                return Err(format!("{}: this id is used twice", mock.id));
            }
        }
        let mocks = answers.into_iter().map(ActiveMock::new).collect();
        *self.lock() = Some(Active { name: name.into(), hosts, mocks, unknown: BTreeSet::new() });
        Ok(())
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
        active.note(format!("CONNECT {host}"));
        true
    }

    pub(crate) fn answer(&self, ask: &Ask, websocket: bool, routed: bool, today: NaiveDate) -> Option<Answer> {
        let mut guard = self.lock();
        let active = guard.as_mut()?;
        let open = active.hosts.is_empty();
        if !open && !active.covers(ask.host) {
            return Some(Answer::Pass);
        }
        if !websocket {
            if let Some(reply) = mocks::reply(&active.mocks, ask, today) {
                return Some(Answer::Reply(reply));
            }
        }
        if open || routed {
            return Some(Answer::Pass);
        }
        active.note(format!("{} {}{}", ask.method, ask.host, ask.path));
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
        Ask { method: "GET", host, path, query: "", body: b"", device: &[] }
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
        assert_eq!(session.report().unwrap().unknown, Vec::<String>::new());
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
            unknown: vec!["CONNECT qa.example.test".into(), "GET qa.example.test/v1/client".into(), "GET qa.example.test/v1/price".into()],
            unused: vec!["orders".into()],
        });
        assert_eq!(session.report(), None);
    }

    #[test]
    fn only_answers_with_its_own_mocks_and_lets_the_rest_through() {
        let session = DataSession::default();
        session.only("No orders", answers()).unwrap();
        let reply = session.answer(&ask("any.example.org", "/v1/client"), false, false, day());
        assert!(matches!(reply, Some(Answer::Reply(r)) if r.id == "client"));
        assert_eq!(session.answer(&ask("any.example.org", "/v1/price"), false, false, day()), Some(Answer::Pass));
        assert_eq!(session.answer(&ask("any.example.org", "/v1/client"), true, false, day()), Some(Answer::Pass));
        assert!(!session.refuse_hidden("any.example.org"));
        session.only("", Vec::new()).unwrap();
        assert_eq!(session.answer(&ask("any.example.org", "/v1/client"), false, false, day()), Some(Answer::Pass));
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
}
