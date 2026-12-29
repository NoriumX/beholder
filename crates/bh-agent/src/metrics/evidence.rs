use super::{header, Header, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Failure {
    pub id: u64,
    pub method: String,
    pub host: String,
    pub path: String,
    pub status: u16,
    pub at: f64,
    pub retry_id: Option<u64>,
    pub retry_status: Option<u16>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub id: u64,
    pub host: String,
    pub path: String,
    pub mime: String,
    pub downloads: usize,
    pub revalidated: usize,
    pub wire_bytes: u64,
    pub largest: u64,
    pub repeated_bytes: u64,
    pub max_age: Option<u64>,
    pub policy: String,
}

pub(super) fn cache_policy(headers: &[Header], max_age: Option<u64>) -> &'static str {
    let control = header(headers, "cache-control")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if control.contains("no-store") {
        "no-store"
    } else if max_age.is_some() {
        "fresh"
    } else if control.contains("no-cache") || control.contains("max-age=") {
        "recheck"
    } else if header(headers, "expires").is_some() {
        "expires"
    } else if header(headers, "etag")
        .or_else(|| header(headers, "last-modified"))
        .is_some()
    {
        "validate"
    } else if !control.is_empty() {
        "other"
    } else {
        "missing"
    }
}

pub(super) fn failures(rows: &[&Row], start: f64) -> Vec<Failure> {
    let mut next = HashMap::new();
    let mut results = Vec::new();
    for &r in rows.iter().rev() {
        let after = next.insert((r.device, r.url), r);
        if !r.failed {
            continue;
        }
        let retry = after.filter(|a| {
            r.method == "GET"
                && (200..300).contains(&a.status)
                && !a.failed
                && r.end
                    .is_some_and(|end| (0.0..=5000.0).contains(&(a.t - end)))
        });
        results.push(Failure {
            id: r.id,
            status: r.status,
            method: r.method.clone(),
            host: r.host.clone(),
            path: r.path.clone(),
            at: r.t - start,
            retry_id: retry.map(|a| a.id),
            retry_status: retry.map(|a| a.status),
        });
    }
    results.reverse();
    results
}

pub(super) fn assets(rows: &[&Row]) -> Vec<Asset> {
    let mut groups = HashMap::new();
    for &r in rows
        .iter()
        .filter(|r| r.method == "GET" && matches!(r.status, 200 | 304) && !r.failed)
    {
        let (item, previous) = groups.entry((r.device, r.url)).or_insert_with(|| {
            (
                Asset {
                    id: r.id,
                    host: r.host.clone(),
                    path: r.path.clone(),
                    mime: r.mime.clone(),
                    policy: r.policy.into(),
                    max_age: r.max_age,
                    ..Asset::default()
                },
                None::<&Row>,
            )
        });
        if r.status == 304 {
            item.revalidated += 1;
            continue;
        }
        if previous.is_some_and(|p| r.repeats(p)) {
            item.repeated_bytes += r.wire;
        }
        if r.wire >= item.largest {
            item.largest = r.wire;
            item.id = r.id;
            item.mime.clone_from(&r.mime);
        }
        item.policy = r.policy.into();
        item.max_age = r.max_age;
        item.downloads += 1;
        item.wire_bytes += r.wire;
        *previous = Some(r);
    }
    let mut result: Vec<_> = groups.into_values().map(|(asset, _)| asset).collect();
    result.sort_unstable_by_key(|a| (std::cmp::Reverse(a.largest), a.id));
    result
}
