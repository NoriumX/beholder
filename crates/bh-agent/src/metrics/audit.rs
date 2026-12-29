use super::Row;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const EVIDENCE: usize = 20;
const BURST_GAP_MS: f64 = 60.0;
const BURST_CALLS: usize = 8;
const POLL_GAPS: usize = 6;
const POLL_JITTER: f64 = 0.15;
const POLL_SHARE: f64 = 0.8;
const REPEATS: usize = 3;
const REPEATED_BYTES: u64 = 20_000;
const PLAIN_BODY: u64 = 2_000;
const PLAIN_BYTES: u64 = 10_000;
const FAILURES: usize = 3;
const COMPRESSION_SAVES: f64 = 0.75;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub kind: String,
    pub title: String,
    pub why: String,
    pub fix: String,
    pub method: String,
    pub host: String,
    pub path: String,
    pub avoidable_requests: usize,
    pub avoidable_bytes: u64,
    pub estimated: bool,
    pub request_ids: Vec<u64>,
}

struct Audit {
    found: Vec<Finding>,
    counted: HashSet<u64>,
}

struct Note<'a> {
    kind: &'a str,
    title: String,
    why: String,
    fix: &'a str,
    rows: Vec<&'a Row>,
}

impl Audit {
    fn add(&mut self, note: Note, extra: Vec<&Row>, saves: Option<f64>) {
        let bytes: u64 = extra.iter().filter(|r| self.counted.insert(r.id)).map(|r| r.wire).sum();
        let first = note.rows[0];
        self.found.push(Finding {
            kind: note.kind.to_string(),
            title: note.title,
            why: note.why,
            fix: note.fix.to_string(),
            method: first.method.clone(),
            host: first.host.clone(),
            path: first.path.clone(),
            avoidable_requests: if saves.is_some() { 0 } else { extra.len() },
            avoidable_bytes: (bytes as f64 * saves.unwrap_or(1.0)).round() as u64,
            estimated: saves.is_some(),
            request_ids: note.rows.iter().rev().take(EVIDENCE).map(|r| r.id).collect(),
        });
    }
}

fn clusters<'a>(rows: &[&'a Row], joins: impl Fn(&Row, &Row) -> bool) -> Vec<Vec<&'a Row>> {
    let mut out: Vec<Vec<&Row>> = Vec::new();
    for row in rows {
        match out.last_mut() {
            Some(group) if joins(group[group.len() - 1], row) => group.push(row),
            _ => out.push(vec![row]),
        }
    }
    out
}

fn clock(ms: f64) -> String {
    let seconds = (ms.max(0.0) / 1000.0).round() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn period(rows: &[&Row]) -> Option<f64> {
    let mut gaps: Vec<f64> = rows.windows(2).map(|w| w[1].t - w[0].t).collect();
    gaps.sort_by(f64::total_cmp);
    let usual = *gaps.get(gaps.len() / 2)?;
    let steady = gaps.iter().filter(|gap| (**gap - usual).abs() < usual * POLL_JITTER).count();
    (usual >= 1_000.0 && steady >= POLL_GAPS && steady as f64 >= gaps.len() as f64 * POLL_SHARE).then_some(usual)
}

fn every(ms: f64) -> String {
    match (ms / 1000.0).round() as u64 {
        1 => "second".into(),
        n => format!("{n} seconds"),
    }
}

pub(super) fn audit(rows: &[&Row], start: f64) -> Vec<Finding> {
    let mut audit = Audit { found: Vec::new(), counted: HashSet::new() };
    let mut groups: HashMap<_, Vec<&Row>> = HashMap::new();
    rows.iter().filter(|r| !r.signal && r.end.is_some()).for_each(|r| groups.entry(r.endpoint()).or_default().push(r));
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(key, _)| *key);

    for ((_, _, path), group) in &groups {
        let good: Vec<&Row> = group.iter().copied().filter(|r| !r.failed).collect();
        let mut by_url: HashMap<u64, Vec<&Row>> = HashMap::new();
        good.iter().filter(|r| r.method == "GET").for_each(|r| by_url.entry(r.url).or_default().push(r));
        let mut by_url: Vec<Vec<&Row>> = by_url.into_values().collect();
        by_url.sort_by_key(|same| same[0].id);

        let together = |a: &Row, b: &Row| a.end.is_some_and(|end| b.t < end);
        let twins: Vec<Vec<&Row>> =
            by_url.iter().flat_map(|same| clusters(same, together)).filter(|c| c.len() > 1).collect();
        if twins.len() >= REPEATS {
            let most = twins.iter().map(Vec::len).max().unwrap_or(2);
            audit.add(
                Note {
                    kind: "duplicate",
                    title: format!("{path} is requested {most} times at once"),
                    why: format!("{} times, identical requests were in flight together.", twins.len()),
                    fix: "Share one in-flight request between the components that ask for it.",
                    rows: twins.concat(),
                },
                twins.iter().flat_map(|c| c[1..].iter().copied()).collect(),
                None,
            );
        }

        let mut polls = false;
        for same in &by_url {
            let Some(gap) = period(same) else { continue };
            polls = true;
            let unchanged: Vec<&Row> = same.windows(2).filter(|w| w[0].body == w[1].body).map(|w| w[1]).collect();
            audit.add(
                Note {
                    kind: "polling",
                    title: format!("{path} is polled every {}", every(gap)),
                    why: format!("{} of {} answers were the same as the one before.", unchanged.len(), same.len() - 1),
                    fix: "Send an ETag and poll less often, or push changes over a WebSocket.",
                    rows: same.clone(),
                },
                unchanged,
                None,
            );
        }
        if !polls {
            let again: Vec<(&Row, bool)> = by_url
                .iter()
                .flat_map(|same| same.windows(2))
                .filter(|w| w[0].body == w[1].body && w[1].wire > 0 && !together(w[0], w[1]))
                .map(|w| (w[1], w[0].max_age.is_some_and(|age| w[1].t - w[0].t < age as f64 * 1000.0)))
                .collect();
            let bytes: u64 = again.iter().map(|(r, _)| r.wire).sum();
            if again.len() >= REPEATS && bytes >= REPEATED_BYTES {
                let fresh = again.iter().filter(|(_, fresh)| *fresh).count() * 2 > again.len();
                let rows: Vec<&Row> = again.iter().map(|(r, _)| *r).collect();
                audit.add(
                    Note {
                        kind: "refetch",
                        title: if fresh {
                            format!("{path} downloads again despite its cache headers")
                        } else {
                            format!("{path} downloads the same body again")
                        },
                        why: format!("{} downloads repeated a body the app already had.", rows.len()),
                        fix: if fresh {
                            "Check that the HTTP client or image component keeps a disk cache."
                        } else {
                            "Add Cache-Control or an ETag so repeats cost a 304."
                        },
                        rows: rows.clone(),
                    },
                    rows,
                    None,
                );
            }
        }

        let bursts: Vec<Vec<&Row>> = clusters(&good, |a, b| b.t - a.t < BURST_GAP_MS)
            .into_iter()
            .filter(|c| c.len() >= BURST_CALLS && c.iter().map(|r| r.url).collect::<HashSet<_>>().len() == c.len())
            .collect();
        if !bursts.is_empty() && good[0].kind.compresses() {
            let most = bursts.iter().map(Vec::len).max().unwrap_or(0);
            let times = if bursts.len() == 1 { "1 burst".to_string() } else { format!("{} bursts", bursts.len()) };
            audit.add(
                Note {
                    kind: "burst",
                    title: format!("{path} is called once per item"),
                    why: format!("{times} of up to {most} calls, each for a different item."),
                    fix: "Add an endpoint that takes several ids, or include the fields in the list response.",
                    rows: bursts.concat(),
                },
                bursts.iter().flat_map(|c| c[1..].iter().copied()).collect(),
                None,
            );
        }

        let plain: Vec<&Row> =
            good.iter().copied().filter(|r| r.kind.compresses() && !r.compressed && r.decoded > PLAIN_BODY).collect();
        if plain.iter().map(|r| r.wire).sum::<u64>() >= PLAIN_BYTES {
            audit.add(
                Note {
                    kind: "uncompressed",
                    title: format!("{path} is sent without compression"),
                    why: format!("{} text responses had no Content-Encoding.", plain.len()),
                    fix: "Turn on gzip or Brotli for this route. The saving assumes text shrinks by 75%.",
                    rows: plain.clone(),
                },
                plain,
                Some(COMPRESSION_SAVES),
            );
        }

        let bad: Vec<&Row> = group.iter().copied().filter(|r| r.failed).collect();
        if bad.len() >= FAILURES {
            let always = bad.len() == group.len();
            let status = bad[bad.len() - 1].status;
            let answer = if status == 0 { "no answer".to_string() } else { status.to_string() };
            audit.add(
                Note {
                    kind: "failing",
                    title: if always {
                        format!("{path} always fails with {answer}")
                    } else {
                        format!("{path} failed {} of {} times, last with {answer}", bad.len(), group.len())
                    },
                    why: format!("Between {} and {}.", clock(bad[0].t - start), clock(bad[bad.len() - 1].t - start)),
                    fix: if always {
                        "Remove the call or restore the route."
                    } else {
                        "Check the server at those times, and wait longer between retries."
                    },
                    rows: bad.clone(),
                },
                if always { bad } else { Vec::new() },
                None,
            );
        }
    }
    audit.found.sort_by(|a, b| {
        b.avoidable_bytes.cmp(&a.avoidable_bytes).then(b.avoidable_requests.cmp(&a.avoidable_requests))
    });
    audit.found
}
