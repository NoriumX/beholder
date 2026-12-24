use crate::{host_matches, HostRules};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DEFAULT_FAILING_AGE: Duration = Duration::from_secs(2);
const MIN_FAILING_CONNECTS: u32 = 2;
const MAX_TRACKED_HOSTS: usize = 4096;

#[derive(Debug, Clone, Copy)]
struct HostActivity {
    connects: u32,
    decrypted: u32,
    last_connect: Instant,
}

#[derive(Debug, Default)]
struct Inner {
    hits: HashMap<String, u64>,
    hosts: HashMap<String, HostActivity>,
}

#[derive(Debug)]
pub struct HostStats {
    failing_age: Duration,
    inner: Mutex<Inner>,
    pub guard: crate::RequestGuard,
    pub data: crate::DataSession,
    device: std::sync::RwLock<Vec<String>>,
}

impl Default for HostStats {
    fn default() -> Self {
        HostStats::with_failing_age(DEFAULT_FAILING_AGE)
    }
}

fn key(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

impl HostStats {
    pub fn with_failing_age(failing_age: Duration) -> Self {
        HostStats {
            failing_age,
            inner: Mutex::new(Inner::default()),
            guard: crate::RequestGuard::default(),
            data: crate::DataSession::default(),
            device: std::sync::RwLock::default(),
        }
    }

    pub fn set_device(&self, names: Vec<String>) {
        *self.device.write().unwrap_or_else(|e| e.into_inner()) = names;
    }

    pub(crate) fn device(&self) -> Vec<String> {
        self.device.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn reset(&self) {
        *self.lock() = Inner::default();
    }

    pub fn record_hit(&self, pattern: &str) {
        *self.lock().hits.entry(key(pattern)).or_insert(0) += 1;
    }

    pub fn hits(&self, pattern: &str) -> u64 {
        self.lock().hits.get(&key(pattern)).copied().unwrap_or(0)
    }

    pub fn record_connect(&self, host: &str) {
        let mut inner = self.lock();
        let tracked = inner.hosts.len();
        let entry = match inner.hosts.get_mut(&key(host)) {
            Some(entry) => entry,
            None if tracked >= MAX_TRACKED_HOSTS => return,
            None => inner.hosts.entry(key(host)).or_insert(HostActivity {
                connects: 0,
                decrypted: 0,
                last_connect: Instant::now(),
            }),
        };
        entry.connects = entry.connects.saturating_add(1);
        entry.last_connect = Instant::now();
    }

    pub fn record_decrypted(&self, host: &str) {
        let mut inner = self.lock();
        if let Some(entry) = inner.hosts.get_mut(&key(host)) {
            entry.decrypted = entry.decrypted.saturating_add(1);
        }
    }

    pub fn suspected_cert_rejections(&self, rules: &HostRules) -> Vec<String> {
        let inner = self.lock();
        let mut hosts: Vec<String> = inner
            .hosts
            .iter()
            .filter(|(host, activity)| {
                activity.connects >= MIN_FAILING_CONNECTS
                    && activity.decrypted == 0
                    && activity.last_connect.elapsed() >= self.failing_age
                    && !rules
                        .skip
                        .iter()
                        .chain(rules.block.iter())
                        .any(|pattern| host_matches(pattern, host))
            })
            .map(|(host, _)| host.clone())
            .collect();
        hosts.sort();
        hosts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats() -> HostStats {
        HostStats::with_failing_age(Duration::ZERO)
    }

    fn rules(skip: &[&str], block: &[&str]) -> HostRules {
        HostRules {
            bypass: Vec::new(),
            skip: skip.iter().map(|s| s.to_string()).collect(),
            block: block.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn hits_are_counted_per_pattern_case_insensitively_and_reset() {
        let stats = stats();
        stats.record_hit("*.B2CLogin.com");
        stats.record_hit("*.b2clogin.com");
        stats.record_hit("other.example.com");
        assert_eq!(stats.hits("*.b2clogin.com"), 2);
        assert_eq!(stats.hits("other.example.com"), 1);
        assert_eq!(stats.hits("unseen.example.com"), 0);
        stats.reset();
        assert_eq!(stats.hits("*.b2clogin.com"), 0);
    }

    #[test]
    fn host_with_two_connects_and_no_decrypted_request_is_suspected() {
        let stats = stats();
        stats.record_connect("pinned.example.com");
        assert!(stats.suspected_cert_rejections(&rules(&[], &[])).is_empty());
        stats.record_connect("Pinned.Example.com");
        assert_eq!(
            stats.suspected_cert_rejections(&rules(&[], &[])),
            vec!["pinned.example.com"]
        );
    }

    #[test]
    fn a_decrypted_request_clears_the_suspicion() {
        let stats = stats();
        stats.record_connect("ok.example.com");
        stats.record_connect("ok.example.com");
        stats.record_decrypted("ok.example.com");
        assert!(stats.suspected_cert_rejections(&rules(&[], &[])).is_empty());
    }

    #[test]
    fn hosts_with_an_enabled_rule_are_never_suspected() {
        let stats = stats();
        for host in ["a.b2clogin.com", "blocked.example.com", "plain.example.com"] {
            stats.record_connect(host);
            stats.record_connect(host);
        }
        assert_eq!(
            stats.suspected_cert_rejections(&rules(&["*.b2clogin.com"], &["blocked.example.com"])),
            vec!["plain.example.com"]
        );
    }

    #[test]
    fn the_last_connect_must_be_old_enough() {
        let stats = HostStats::with_failing_age(Duration::from_millis(150));
        stats.record_connect("slow.example.com");
        stats.record_connect("slow.example.com");
        assert!(stats.suspected_cert_rejections(&rules(&[], &[])).is_empty());
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            stats.suspected_cert_rejections(&rules(&[], &[])),
            vec!["slow.example.com"]
        );
    }

    #[test]
    fn default_age_is_two_seconds() {
        assert_eq!(DEFAULT_FAILING_AGE, Duration::from_secs(2));
        stats().reset();
    }

    #[test]
    fn reset_forgets_hosts() {
        let stats = stats();
        stats.record_connect("x.example.com");
        stats.record_connect("x.example.com");
        stats.reset();
        assert!(stats.suspected_cert_rejections(&rules(&[], &[])).is_empty());
    }

    #[test]
    fn each_session_keeps_its_own_guard_rules_hits_and_watch() {
        let a = HostStats::default();
        let b = HostStats::default();
        a.guard.set(vec![crate::GuardRule { method: "POST".into(), path: "/orders".into(), host: None }]);
        a.guard.watch();
        assert_eq!(b.guard.check("POST", "h", "/orders"), None);
        assert!(a.guard.check("POST", "h", "/orders").is_some());
        assert!(b.guard.take_hits().is_empty());
        assert_eq!(a.guard.take_hits(), vec!["POST /orders"]);
        b.guard.set(Vec::new());
        b.guard.clear();
        assert!(a.guard.check("POST", "h", "/orders").is_some());
        assert_eq!(a.guard.seen().len(), 2);
        assert!(b.guard.seen().is_empty());
    }
}
