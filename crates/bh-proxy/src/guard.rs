use crate::host_matches;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const LAB_RUN: &str = "x-beholder-lab-run";
pub const LAB_RECEIPT: &str = "x-beholder-lab-receipt";

#[derive(Debug, Clone)]
pub(crate) struct SimulationResponse {
    pub run: Option<String>,
    pub result: Arc<OnceLock<SimulationResult>>,
}

#[derive(Debug)]
pub(crate) enum SimulationResult {
    Response(u16, Option<String>),
    Interrupted,
}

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
    isolated: Option<Vec<String>>,
    local: Option<Vec<bh_core::Route>>,
    reads: Vec<bh_core::routes::PostRead>,
    simulation: Option<bh_core::routes::PostEndpoint>,
    run: Option<String>,
    response: Option<SimulationResponse>,
    restart: bool,
    lookup: Option<SimulationResponse>,
    interrupted_lookups: u32,
    retry: Option<(Instant, Option<Duration>)>,
}

pub(crate) enum Destination {
    Normal,
    DraftRead,
    Simulation,
    Status,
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
        self.catalog_run(rules, local, reads, simulation, None);
    }

    pub fn catalog_run(
        &self,
        rules: Vec<GuardRule>,
        local: Option<&[bh_core::Route]>,
        reads: &[bh_core::routes::PostRead],
        simulation: Option<&bh_core::routes::PostEndpoint>,
        run: Option<&str>,
    ) {
        let local = local.or_else(|| simulation.map(|_| &[][..]));
        let local = local.map(|routes| routes.to_vec());
        *self.lock() = State { rules, local, reads: reads.to_vec(), simulation: simulation.cloned(), run: run.map(String::from), catalog: true, ..Default::default() };
    }

    pub fn isolate(&self, routes: Vec<String>, rules: Vec<GuardRule>) {
        *self.lock() = State { rules, isolated: Some(routes), ..Default::default() };
    }

    pub fn local_only(&self) -> bool {
        let state = self.lock();
        state.local.is_some() || state.isolated.is_some()
    }

    pub(crate) fn only_refuses(&self) -> bool {
        let state = self.lock();
        !state.catalog && state.local.is_none() && state.simulation.is_none() && state.run.is_none()
    }

    pub(crate) fn saw(&self, path: &str) {
        if let Some(seen) = self.lock().seen.as_mut() {
            seen.push(path.to_string());
        }
    }

    pub(crate) fn simulation_run(&self) -> Option<String> {
        self.lock().run.clone()
    }

    pub(crate) fn capture_routes(&self, shared: crate::SharedRoutes) -> Result<(Option<String>, crate::SharedRoutes), crate::ProxyError> {
        let (run, routes) = {
            let state = self.lock();
            let Some(run) = &state.run else { return Ok((None, shared)) };
            (run.clone(), state.local.clone().unwrap_or_default())
        };
        let current = shared.read().unwrap_or_else(|e| e.into_inner());
        if current.share.is_some() || routes.is_empty() || !routes.iter().all(|r| current.routes.contains(r)) {
            return Err(crate::ProxyError::Build("Lab routes changed before capture. Check services again.".into()));
        }
        let pinned = crate::ActiveRoutes {
            enabled: routes.iter().map(|r| r.key.clone()).collect(), routes, ..Default::default()
        };
        Ok((Some(run), Arc::new(std::sync::RwLock::new(pinned))))
    }

    pub(crate) fn start_simulation(&self, path: &str, run: Option<String>) -> Option<SimulationResponse> {
        let mut state = self.lock();
        if state.simulation.as_ref()?.path != path || state.run != run {
            return None;
        }
        if state.response.is_some() {
            if let Some((start, elapsed @ None)) = &mut state.retry {
                *elapsed = Some(start.elapsed());
                return None;
            }
            state.hits.push(format!("POST {path}"));
            return None;
        }
        let response = SimulationResponse { run, result: Arc::new(OnceLock::new()) };
        state.response = Some(response.clone());
        Some(response)
    }

    pub fn expect_receiver_restart(&self) {
        self.lock().restart = true;
    }

    pub(crate) fn start_lookup(&self, run: Option<String>) -> Option<SimulationResponse> {
        let mut state = self.lock();
        if !state.restart || run.is_none() || state.run != run
            || !matches!(state.response.as_ref()?.result.get(), Some(SimulationResult::Interrupted))
            || state.lookup.as_ref().is_some_and(|r| matches!(r.result.get(), None | Some(SimulationResult::Response(200, _)))) {
            return None;
        }
        if matches!(state.lookup.as_ref().and_then(|r| r.result.get()), Some(SimulationResult::Interrupted)) {
            state.interrupted_lookups = state.interrupted_lookups.saturating_add(1);
        }
        let response = SimulationResponse { run, result: Arc::new(OnceLock::new()) };
        state.lookup = Some(response.clone());
        Some(response)
    }

    pub fn lookup_interrupted(&self) -> bool {
        matches!(self.lock().lookup.as_ref().and_then(|r| r.result.get()), Some(SimulationResult::Interrupted))
    }

    pub fn interrupted_lookups(&self, run: &str) -> u32 {
        let state = self.lock();
        if state.run.as_deref() == Some(run) { state.interrupted_lookups } else { 0 }
    }

    pub fn recovered_receipt(&self, run: &str) -> Option<String> {
        let state = self.lock();
        let lookup = state.lookup.as_ref()?;
        match lookup.result.get()? {
            SimulationResult::Response(200, id) if lookup.run.as_deref() == Some(run) => id.clone(),
            _ => None,
        }
    }

    pub fn simulation_started(&self) -> bool {
        self.lock().response.is_some()
    }

    pub fn watch_retry(&self, run: &str) -> bool {
        let mut state = self.lock();
        if state.run.as_deref() != Some(run) || state.retry.is_some()
            || state.response.as_ref().and_then(|r| r.result.get()).is_none() {
            return false;
        }
        state.retry = Some((Instant::now(), None));
        true
    }

    pub fn finish_retry(&self) -> Option<Duration> {
        self.lock().retry.take()?.1
    }

    pub fn simulation_status(&self) -> Option<u16> {
        match self.lock().response.as_ref()?.result.get()? {
            SimulationResult::Response(code, _) => Some(*code),
            SimulationResult::Interrupted => Some(502),
        }
    }

    pub fn simulation_receipt(&self, run: &str) -> Option<String> {
        let state = self.lock();
        let response = state.response.as_ref()?;
        if response.run.as_deref() != Some(run) {
            return None;
        }
        match response.result.get()? {
            SimulationResult::Response(_, id) => id.clone(),
            SimulationResult::Interrupted => None,
        }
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
        match self.destination(method, host, path, route, self.simulation_run().as_deref()) {
            Ok(Destination::Normal | Destination::DraftRead) => None,
            Ok(Destination::Simulation | Destination::Status) => Some("requires the local simulation receiver".into()),
            Err(reason) => Some(reason),
        }
    }

    pub(crate) fn destination(&self, method: &str, host: &str, path: &str, route: Option<&bh_core::types::RoutedTo>, run: Option<&str>) -> Result<Destination, String> {
        let mut state = self.lock();
        if state.run.as_deref() != run {
            return Err("catalog run changed".into());
        }
        if route.is_some() && !state.catalog && state.isolated.is_none() {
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
        let outside = state.isolated.as_ref().is_some_and(|ids| {
            !route.is_some_and(|r| ids.contains(&r.route_id) && bh_core::parse_target(&r.target).is_some())
        });
        if !hit && !outside {
            if let Some(local) = &state.local {
                let allowed = route.is_some_and(|r| local.iter().any(|item| item.id == r.route_id && item.target == r.target));
                if let Some(sim) = state.simulation.as_ref().filter(|s| state.restart && path.strip_suffix("/status") == Some(s.path.as_str())) {
                    if allowed && method == "GET" && route.is_some_and(|r| r.route_id == sim.service && bh_core::parse_target(&r.target).is_some()) {
                        return Ok(Destination::Status);
                    }
                    return Err("status route mismatch".into());
                }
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
                    if state.run.is_some() && state.simulation.is_none() && !matches!(method, "GET" | "HEAD" | "OPTIONS") {
                        state.hits.push(format!("{method} {path}"));
                    }
                    return Err("outside the local read set".into());
                }
                if state.run.is_some() && state.simulation.is_none() {
                    return Ok(Destination::DraftRead);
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
    fn retry_observation_never_forwards_a_duplicate_or_exempts_extra_requests() {
        let guard = RequestGuard::default();
        let endpoint = bh_core::routes::PostEndpoint { service: "cart".into(), path: "/submit".into() };
        guard.catalog_run(vec![], Some(&[]), &[], Some(&endpoint), Some("test"));
        let submit = || guard.start_simulation(&endpoint.path, guard.simulation_run());
        let response = submit().unwrap();
        assert!(!guard.watch_retry("test"));
        response.result.set(SimulationResult::Response(409, None)).unwrap();
        assert!(!guard.watch_retry("other"));
        assert!(guard.watch_retry("test"));
        assert!(guard.start_simulation(&endpoint.path, Some("other".into())).is_none());
        assert!(guard.finish_retry().is_none());
        assert!(guard.watch_retry("test"));
        assert!(submit().is_none());
        assert!(submit().is_none());
        assert!(guard.finish_retry().is_some());
        assert_eq!(guard.take_hits(), ["POST /submit"]);
        assert!(submit().is_none());
        assert_eq!(guard.take_hits(), ["POST /submit"]);
    }

    #[test]
    fn status_retries_only_count_interrupted_reads_of_the_active_run() {
        let guard = RequestGuard::default();
        let endpoint = bh_core::routes::PostEndpoint { service: "cart".into(), path: "/submit".into() };
        guard.catalog_run(vec![], Some(&[]), &[], Some(&endpoint), Some("test"));
        guard.expect_receiver_restart();
        let response = guard.start_simulation(&endpoint.path, guard.simulation_run()).unwrap();
        response.result.set(SimulationResult::Interrupted).unwrap();
        let lookup = || guard.start_lookup(guard.simulation_run()).unwrap();
        lookup().result.set(SimulationResult::Response(502, None)).unwrap();
        assert!(!guard.lookup_interrupted());
        lookup().result.set(SimulationResult::Interrupted).unwrap();
        assert!(guard.lookup_interrupted());
        assert!(guard.start_lookup(Some("other".into())).is_none());
        assert_eq!(guard.interrupted_lookups("test"), 0);
        lookup().result.set(SimulationResult::Response(200, Some("receipt".into()))).unwrap();
        assert!(!guard.lookup_interrupted());
        assert_eq!(guard.interrupted_lookups("test"), 1);
        assert_eq!(guard.interrupted_lookups("other"), 0);
        guard.clear();
        assert_eq!(guard.interrupted_lookups("test"), 0);
    }

    #[test]
    fn a_gateway_reply_is_not_a_transport_interruption() {
        let guard = RequestGuard::default();
        let endpoint = bh_core::routes::PostEndpoint { service: "cart".into(), path: "/submit".into() };
        guard.catalog_run(vec![], Some(&[]), &[], Some(&endpoint), Some("test"));
        guard.expect_receiver_restart();
        let response = guard.start_simulation(&endpoint.path, guard.simulation_run()).unwrap();
        response.result.set(SimulationResult::Response(502, None)).unwrap();
        assert!(guard.start_lookup(guard.simulation_run()).is_none());
    }

    #[test]
    fn a_stale_submission_cannot_spend_the_next_runs_allowance() {
        let guard = RequestGuard::default();
        let endpoint = bh_core::routes::PostEndpoint { service: "cart".into(), path: "/cart/submit".into() };
        guard.catalog_run(vec![], Some(&[]), &[], Some(&endpoint), Some("first"));
        let stale = guard.simulation_run();
        guard.catalog_run(vec![], Some(&[]), &[], Some(&endpoint), Some("second"));
        assert!(guard.start_simulation(&endpoint.path, stale).is_none());
        assert!(!guard.simulation_started());
        let response = guard.start_simulation(&endpoint.path, guard.simulation_run()).unwrap();
        assert!(guard.simulation_started());
        assert!(guard.simulation_status().is_none());
        response.result.set(SimulationResult::Response(409, None)).unwrap();
        assert_eq!(guard.simulation_status(), Some(409));
        assert!(guard.simulation_started());
        assert!(guard.take_hits().is_empty());
        guard.clear();
        assert!(!guard.simulation_started());
    }

    #[test]
    fn isolated_suites_allow_only_selected_loopback_targets_and_own_mocks() {
        let guard = RequestGuard::default();
        let rules = vec![GuardRule { method: "DELETE".into(), path: "/*".into(), host: None }];
        guard.isolate(vec!["items".into()], rules);
        let routed = bh_core::types::RoutedTo { route_id: "items".into(), target: "http://localhost:1234".into() };
        assert!(guard.check_route("DELETE", "example.test", "/write", Some(&routed)).is_some());
        assert_eq!(guard.take_hits(), ["DELETE /write"]);
        assert!(guard.local_only() && guard.only_refuses());
        let call = |id: &str, target: &str| guard.check_route("POST", "example.test", "/write",
            Some(&bh_core::types::RoutedTo { route_id: id.into(), target: target.into() }));
        assert_eq!(call("items", "http://127.0.0.1:3456"), None);
        assert!(call("other", "http://127.0.0.1:3456").is_some());
        assert!(call("items", "https://example.test").is_some());
        assert!(guard.check("GET", "example.test", "/").is_some());
        assert_eq!(guard.take_hits().len(), 3);
        guard.clear();
        assert!(!guard.local_only());
    }

    #[test]
    fn unexpected_writes_fail_a_scoped_draft_even_outside_the_named_paths() {
        let guard = RequestGuard::default();
        guard.catalog_run(vec![], Some(&[]), &[], None, Some("isolated"));
        assert!(guard.check("POST", "example.test", "/unexpected").is_some());
        assert_eq!(guard.take_hits(), ["POST /unexpected"]);
    }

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
