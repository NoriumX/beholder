use std::collections::{BTreeSet, HashSet};

pub fn missing(table: &bh_proxy::SharedRoutes, ids: &[String]) -> Vec<String> {
    let active = table.read().unwrap_or_else(|e| e.into_inner());
    let absent: BTreeSet<String> = ids.iter().filter(|id| !active.routes.iter().any(|r| &r.id == *id)).cloned().collect();
    absent.into_iter().collect()
}

#[derive(Debug, Default)]
pub struct RouteLeases {
    holders: usize,
    ids: BTreeSet<String>,
    previous: HashSet<String>,
}

impl RouteLeases {
    pub fn check(&self, ids: &[String]) -> Result<(), String> {
        if self.holders == 0 {
            return Ok(());
        }
        let wanted: BTreeSet<String> = ids.iter().cloned().collect();
        if wanted == self.ids {
            return Ok(());
        }
        let show = |set: &BTreeSet<String>| if set.is_empty() { "none".to_string() } else { set.iter().cloned().collect::<Vec<_>>().join(", ") };
        Err(format!(
            "routes [{}] are on for other runs; this run needs [{}]. Runs that capture on different devices must use the same routes",
            show(&self.ids),
            show(&wanted)
        ))
    }

    pub fn acquire(&mut self, table: &bh_proxy::SharedRoutes, ids: &[String]) -> Result<(), String> {
        self.check(ids)?;
        if self.holders == 0 {
            self.previous = table.read().unwrap_or_else(|e| e.into_inner()).enabled.clone();
            self.ids = ids.iter().cloned().collect();
            self.apply(table);
        }
        self.holders += 1;
        Ok(())
    }

    pub fn reapply(&self, table: &bh_proxy::SharedRoutes) {
        if self.holders > 0 {
            self.apply(table);
        }
    }

    fn apply(&self, table: &bh_proxy::SharedRoutes) {
        let mut active = table.write().unwrap_or_else(|e| e.into_inner());
        let keys: Vec<String> = active.routes.iter().filter(|r| self.ids.contains(&r.id)).map(|r| r.key.clone()).collect();
        active.enabled.extend(keys);
    }

    pub fn release(&mut self, table: &bh_proxy::SharedRoutes) {
        if self.holders == 0 {
            return;
        }
        self.holders -= 1;
        if self.holders == 0 {
            table.write().unwrap_or_else(|e| e.into_inner()).enabled = std::mem::take(&mut self.previous);
            self.ids.clear();
        }
    }

    pub fn holders(&self) -> usize {
        self.holders
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bh_core::Route;

    fn table() -> bh_proxy::SharedRoutes {
        let table = bh_proxy::SharedRoutes::default();
        {
            let mut active = table.write().unwrap();
            for id in ["a", "b"] {
                let route: Route = serde_json::from_value(serde_json::json!({
                    "id": id, "match": { "pathPrefix": format!("/{id}") }, "target": "http://127.0.0.1:1"
                }))
                .unwrap();
                active.routes.push(Route { key: format!("key-{id}"), ..route });
            }
            active.enabled.insert("user".into());
        }
        table
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn enabled(table: &bh_proxy::SharedRoutes) -> Vec<String> {
        let mut keys: Vec<String> = table.read().unwrap().enabled.iter().cloned().collect();
        keys.sort();
        keys
    }

    #[test]
    fn names_the_routes_that_no_file_provides() {
        let table = table();
        assert!(missing(&table, &ids(&["a", "b"])).is_empty());
        assert_eq!(missing(&table, &ids(&["gone", "a", "gone", "away"])), ["away", "gone"]);
        assert_eq!(missing(&bh_proxy::SharedRoutes::default(), &ids(&["a"])), ["a"]);
    }

    #[test]
    fn the_same_set_is_shared_and_restored_after_the_last_run() {
        let table = table();
        let mut leases = RouteLeases::default();
        leases.acquire(&table, &ids(&["a"])).unwrap();
        assert_eq!(enabled(&table), vec!["key-a", "user"]);
        leases.acquire(&table, &ids(&["a"])).unwrap();
        leases.release(&table);
        assert_eq!(enabled(&table), vec!["key-a", "user"]);
        leases.release(&table);
        assert_eq!(enabled(&table), vec!["user"]);
        assert_eq!(leases.holders(), 0);
    }

    #[test]
    fn a_different_set_including_the_empty_one_is_rejected_while_runs_hold_routes() {
        let table = table();
        let mut leases = RouteLeases::default();
        leases.acquire(&table, &ids(&["a"])).unwrap();
        let error = leases.acquire(&table, &ids(&["a", "b"])).unwrap_err();
        assert!(error.contains("[a]") && error.contains("[a, b]"));
        let error = leases.acquire(&table, &[]).unwrap_err();
        assert!(error.contains("[none]"));
        assert_eq!(leases.holders(), 1);
        assert_eq!(enabled(&table), vec!["key-a", "user"]);
        leases.release(&table);
        leases.acquire(&table, &ids(&["b"])).unwrap();
        assert_eq!(enabled(&table), vec!["key-b", "user"]);
    }

    #[test]
    fn runs_without_routes_share_and_keep_routes_off_for_later_runs() {
        let table = table();
        let mut leases = RouteLeases::default();
        leases.acquire(&table, &[]).unwrap();
        leases.acquire(&table, &[]).unwrap();
        assert!(leases.acquire(&table, &ids(&["a"])).is_err());
        assert_eq!(enabled(&table), vec!["user"]);
    }

    #[test]
    fn routes_loaded_after_the_lease_are_enabled_on_reapply() {
        let table = bh_proxy::SharedRoutes::default();
        let mut leases = RouteLeases::default();
        leases.acquire(&table, &ids(&["a"])).unwrap();
        assert!(enabled(&table).is_empty());
        table.write().unwrap().routes.push(Route { key: "key-a".into(), ..serde_json::from_value(serde_json::json!({
            "id": "a", "match": { "pathPrefix": "/a" }, "target": "http://127.0.0.1:1"
        })).unwrap() });
        leases.reapply(&table);
        assert_eq!(enabled(&table), vec!["key-a"]);
        leases.release(&table);
        assert!(enabled(&table).is_empty());
    }
}
