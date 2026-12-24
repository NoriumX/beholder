use crate::Verdict;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct OrderCheck {
    pub app: String,
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub idempotent: bool,
    #[serde(default)]
    pub noise: Vec<String>,
}

impl OrderCheck {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty()
            || self.app.trim().is_empty()
            || !self.path.starts_with('/')
            || self
                .noise
                .iter()
                .any(|p| p == &self.path || !p.starts_with('/'))
        {
            return Err(
                "An order needs an app, a unique id and a path outside its noise list".into(),
            );
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RowCount {
    pub at_ms: u64,
    pub order_id: String,
    pub rows: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    pub at_ms: u64,
    pub method: String,
    pub path: String,
    pub order_id: Option<String>,
    pub receipt: Option<Receipt>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Receipt {
    pub at_ms: u64,
    pub order_id: String,
    pub id: String,
    pub accepted: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Effects {
    pub app: String,
    pub complete: bool,
    pub before: Option<RowCount>,
    pub after: Option<RowCount>,
    pub requests: Vec<Request>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    pub step: usize,
    pub id: String,
    pub at_ms: u64,
    pub observed: usize,
    pub attempts: usize,
    pub accepted: usize,
    pub committed: Option<u64>,
    pub linked: bool,
}

#[derive(Default)]
pub(crate) struct Evidence<'a> {
    orders: BTreeSet<(&'a str, &'a str)>,
    observed: BTreeSet<(&'a str, &'a str)>,
    receipts: BTreeMap<(&'a str, &'a str), &'a str>,
}

pub(crate) fn audit<'a>(
    evidence: &mut Evidence<'a>,
    check: &'a OrderCheck,
    data: Option<&'a Effects>,
    step: usize,
    start: u64,
    previous: u64,
    end: u64,
) -> (Timeline, Option<(Verdict, &'static str)>) {
    let mut summary = Timeline {
        step,
        id: check.id.clone(),
        at_ms: start,
        observed: 0,
        attempts: 0,
        accepted: 0,
        committed: None,
        linked: false,
    };
    macro_rules! stop {
        ($verdict:ident,$reason:literal) => {
            return (summary, Some((Verdict::$verdict, $reason)))
        };
    }
    let Some(data) = data.filter(|e| e.app == check.app) else {
        stop!(Inconclusive, "No capture for this app");
    };
    if !evidence.orders.insert((&check.app, &check.id)) {
        stop!(Fail, "The order ID was already used by another step");
    }
    let mut receipts = BTreeSet::new();
    let mut last_request = start;
    let mut missing = false;
    let mut rejected = false;
    let mut conflict = evidence.observed.contains(&(&check.app, &check.id));
    for req in &data.requests {
        let endpoint = req.method == "POST" && req.path == check.path;
        let matches = endpoint && req.order_id.as_ref() == Some(&check.id);
        let in_window = (start..=end).contains(&req.at_ms);
        if let Some(r) = &req.receipt {
            evidence.observed.insert((&check.app, &r.order_id));
            if !r.id.trim().is_empty() {
                let owner = evidence
                    .receipts
                    .entry((&check.app, &r.id))
                    .or_insert(&r.order_id);
                conflict |= *owner != r.order_id;
            }
            conflict |= !matches && evidence.orders.contains(&(&check.app, &r.order_id));
        }
        if !in_window || check.noise.contains(&req.path) {
            conflict |= matches;
            continue;
        }
        if !matches {
            if endpoint {
                if let Some(id) = req.order_id.as_deref().filter(|id| !id.trim().is_empty()) {
                    evidence.observed.insert((&check.app, id));
                    conflict |= evidence.orders.contains(&(&check.app, id));
                } else {
                    missing = true;
                }
            }
            summary.observed += 1;
            continue;
        }
        last_request = last_request.max(req.at_ms);
        summary.attempts += 1;
        match &req.receipt {
            Some(r)
                if (req.at_ms..=end).contains(&r.at_ms)
                    && r.order_id == check.id
                    && !r.id.trim().is_empty() =>
            {
                if r.accepted {
                    receipts.insert(&r.id);
                } else {
                    rejected = true;
                }
            }
            _ => missing = true,
        }
    }
    summary.accepted = receipts.len();
    if let (Some(before), Some(after)) = (&data.before, &data.after) {
        if before.order_id == check.id
            && after.order_id == check.id
            && (previous..=start).contains(&before.at_ms)
            && (last_request..=end).contains(&after.at_ms)
        {
            if before.rows != 0 {
                stop!(Fail, "The order existed before input");
            }
            summary.committed = Some(after.rows);
        }
    }
    if summary.committed.is_some_and(|n| n > 1) || summary.accepted > 1 {
        stop!(Fail, "Duplicate receipts or committed orders");
    }
    if summary.attempts > 1 && !check.idempotent {
        stop!(Fail, "This endpoint forbids repeated attempts");
    }
    if conflict {
        stop!(
            Inconclusive,
            "Order evidence conflicts across requests or steps"
        );
    }
    if !data.complete || summary.committed.is_none() {
        stop!(Inconclusive, "Missing capture or scoped SQLite evidence");
    }
    if summary.attempts == 0 {
        stop!(Fail, "No request matched the order");
    }
    if missing {
        stop!(Inconclusive, "A matching receipt is missing");
    }
    if rejected || summary.accepted != 1 || summary.committed != Some(1) {
        stop!(
            Fail,
            "The order was not accepted and committed exactly once"
        );
    }
    summary.linked = true;
    (summary, None)
}
