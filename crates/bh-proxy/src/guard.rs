use crate::host_matches;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone, PartialEq)]
pub struct GuardRule {
    pub method: String,
    pub path: String,
    pub host: Option<String>,
}

#[derive(Debug, Default)]
struct State {
    rules: Vec<GuardRule>,
    hits: Vec<String>,
    seen: Option<Vec<String>>,
    catalog: bool,
    local: Option<Vec<(String, String)>>,
    reads: Vec<bh_core::routes::PostRead>,
    simulation: Option<bh_core::routes::PostEndpoint>,
    response: Option<Arc<OnceLock<u16>>>,
}

pub(crate) enum Destination {
    Normal,
    Simulation,
}

#[derive(Debug, Default)]
pub struct RequestGuard {
    state: Mutex<State>,
}

pub fn path_matches(pattern: &str, path: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == path;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if path.len() < first.len() + last.len() || !path.starts_with(first) || !path.ends_with(last) {
        return false;
    }
    let mut rest = &path[first.len()..path.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

impl RequestGuard {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set(&self, rules: Vec<GuardRule>) {
        *self.lock() = State { rules, ..Default::default() };
    }

    pub fn catalog(&self, rules: Vec<GuardRule>, local: Option<&[bh_core::Route]>) {
        self.catalog_reads(rules, local, &[]);
    }

    pub fn catalog_reads(&self, rules: Vec<GuardRule>, local: Option<&[bh_core::Route]>, reads: &[bh_core::routes::PostRead]) {
        self.catalog_fixture(rules, local, reads, None);
    }

    pub fn catalog_fixture(
        &self,
        rules: Vec<GuardRule>,
        local: Option<&[bh_core::Route]>,
        reads: &[bh_core::routes::PostRead],
        simulation: Option<&bh_core::routes::PostEndpoint>,
    ) {
        let local = local.or_else(|| simulation.map(|_| &[][..]));
        let local = local.map(|routes| routes.iter().map(|r| (r.id.clone(), r.target.clone())).collect());
        *self.lock() = State { rules, local, reads: reads.to_vec(), simulation: simulation.cloned(), catalog: true, ..Default::default() };
    }

    pub fn local_only(&self) -> bool {
        self.lock().local.is_some()
    }

    pub(crate) fn start_simulation(&self, path: &str) -> Option<Arc<OnceLock<u16>>> {
        let mut state = self.lock();
        if state.simulation.as_ref()?.path != path {
            return None;
        }
        if state.response.is_some() {
            state.hits.push(format!("POST {path}"));
            return None;
        }
        let response = Arc::new(OnceLock::new());
        state.response = Some(response.clone());
        Some(response)
    }

    pub fn simulation_status(&self) -> Option<u16> {
        self.lock().response.as_ref()?.get().copied()
    }

    pub fn simulating(&self) -> bool {
        self.lock().simulation.is_some()
    }

    pub fn clear(&self) {
        self.set(Vec::new());
    }

    pub fn check(&self, method: &str, host: &str, path: &str) -> Option<String> {
        self.check_route(method, host, path, None)
    }

    pub fn check_route(&self, method: &str, host: &str, path: &str, route: Option<&bh_core::types::RoutedTo>) -> Option<String> {
        match self.destination(method, host, path, route) {
            Ok(Destination::Normal) => None,
            Ok(Destination::Simulation) => Some("requires the local simulation receiver".into()),
            Err(reason) => Some(reason),
        }
    }

    pub(crate) fn destination(&self, method: &str, host: &str, path: &str, route: Option<&bh_core::types::RoutedTo>) -> Result<Destination, String> {
        let mut state = self.lock();
        if route.is_some() && !state.catalog {
            return Ok(Destination::Normal);
        }
        if let Some(seen) = state.seen.as_mut() {
            seen.push(path.to_string());
        }
        let hit = state.rules.iter().any(|rule| {
            (rule.method == "*" || rule.method.eq_ignore_ascii_case(method))
                && path_matches(&rule.path.to_ascii_lowercase(), &path.to_ascii_lowercase())
                && rule.host.as_deref().is_none_or(|h| host_matches(h, host))
        });
        if !hit {
            if let Some(local) = &state.local {
                let allowed = route.is_some_and(|r| local.iter().any(|(id, target)| id == &r.route_id && target == &r.target));
                if let Some(sim) = state.simulation.as_ref().filter(|s| s.path == path) {
                    if allowed && method == "POST" && route.is_some_and(|r| r.route_id == sim.service && bh_core::parse_target(&r.target).is_some()) {
                        return Ok(Destination::Simulation);
                    }
                    return Err("simulation route mismatch".into());
                }
                let query = method == "POST" && route.is_some_and(|r| {
                    state.reads.iter().any(|read| read.service == r.route_id && read.path == path)
                });
                if !allowed || !(method == "GET" || query) {
                    return Err("outside the local read set".into());
                }
            }
            return Ok(Destination::Normal);
        }
        let line = format!("{} {}", method.to_ascii_uppercase(), path);
        state.hits.push(line.clone());
        Err(line)
    }

    pub fn watch(&self) {
        self.lock().seen = Some(Vec::new());
    }

    pub fn unwatch(&self) {
        self.lock().seen = None;
    }

    pub fn seen(&self) -> Vec<String> {
        self.lock().seen.clone().unwrap_or_default()
    }

    pub fn take_hits(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watch_records_every_checked_path() {
        let guard = RequestGuard::default();
        guard.check("GET", "a.com", "/before");
        guard.watch();
        guard.check("GET", "a.com", "/v0.1/public/codepush/update_check");
        assert_eq!(guard.seen(), vec!["/v0.1/public/codepush/update_check"]);
        guard.clear();
        assert!(guard.seen().is_empty());
    }

    #[test]
    fn globs_match_paths() {
        assert!(path_matches("/orders/*", "/orders/58213"));
        assert!(path_matches("/orders", "/orders"));
        assert!(!path_matches("/orders", "/orders/1"));
        assert!(path_matches("/api/*/orders/*", "/api/v2/orders/9"));
        assert!(!path_matches("/orders/*", "/order"));
        assert!(path_matches("*", "/anything"));
    }

    #[test]
    fn a_matching_request_is_blocked_and_reported_once() {
        let guard = RequestGuard::default();
        assert_eq!(guard.check("POST", "api.example.com", "/orders/1"), None);
        guard.set(vec![
            GuardRule { method: "POST".into(), path: "/orders/*".into(), host: None },
            GuardRule { method: "PUT".into(), path: "/cart".into(), host: Some("*.qa.example.com".into()) },
        ]);
        assert_eq!(guard.check("post", "api.example.com", "/orders/1").as_deref(), Some("POST /orders/1"));
        assert_eq!(guard.check("GET", "api.example.com", "/orders/1"), None);
        assert_eq!(guard.check("PUT", "api.example.com", "/cart"), None);
        assert!(guard.check("PUT", "a.qa.example.com", "/cart").is_some());
        assert_eq!(guard.take_hits(), vec!["POST /orders/1", "PUT /cart"]);
        guard.set(vec![GuardRule { method: "*".into(), path: "/orders/*".into(), host: None }]);
        assert!(guard.check("GET", "api.example.com", "/orders/1").is_some());
        assert!(guard.check("DELETE", "api.example.com", "/orders/1").is_some());
        assert_eq!(guard.take_hits().len(), 2);
        assert!(guard.take_hits().is_empty());
        guard.clear();
        assert_eq!(guard.check("POST", "api.example.com", "/orders/1"), None);
    }
}
