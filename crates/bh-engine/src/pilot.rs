use crate::{Verdict, LIMIT};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Study {
    version: u8,
    expected: BTreeMap<String, Verdict>,
    pairs: Vec<Pair>,
    authoring_ms: Option<u64>,
    repair_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Pair {
    layout: String,
    case: String,
    candidate_first: bool,
    candidate: Run,
    reference: Run,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Run {
    id: String,
    fixture: String,
    verdict: Verdict,
    duration_ms: u64,
    wrong_target: Option<bool>,
    duplicate_input: Option<bool>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub false_passes: usize,
    pub false_failures: usize,
    pub inconclusive: usize,
    pub mismatches: usize,
    pub duplicate_inputs: usize,
    pub wrong_targets: usize,
    pub unverified_inputs: usize,
    pub median_ms: f64,
    pub p95_ms: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub pairs: usize,
    pub reference: Metrics,
    pub candidate: Metrics,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub layouts: BTreeMap<String, Layout>,
    pub blockers: BTreeSet<&'static str>,
    pub authoring_ms: Option<u64>,
    pub repair_ms: Option<u64>,
}

fn metrics<'a>(samples: impl Iterator<Item = (&'a Run, Verdict)>) -> Metrics {
    use Verdict::*;
    let mut result = Metrics::default();
    let mut times = Vec::new();
    for (run, expected) in samples {
        times.push(run.duration_ms);
        result.mismatches += usize::from(run.verdict != expected);
        result.false_passes += usize::from(run.verdict == Pass && expected != Pass);
        result.false_failures += usize::from(run.verdict == Fail && expected == Pass);
        result.inconclusive += usize::from(run.verdict == Inconclusive);
        result.wrong_targets += usize::from(run.wrong_target == Some(true));
        result.duplicate_inputs += usize::from(run.duplicate_input == Some(true));
        result.unverified_inputs +=
            usize::from(run.wrong_target.is_none() || run.duplicate_input.is_none());
    }
    times.sort_unstable();
    let n = times.len();
    result.median_ms = (times[(n - 1) / 2] as f64 + times[n / 2] as f64) / 2.0;
    result.p95_ms = times[(95 * n).div_ceil(100) - 1];
    result
}

pub fn pilot(bytes: &[u8]) -> Result<Report, String> {
    if bytes.len() > LIMIT {
        return Err("Pilot exceeds 4 MiB".into());
    }
    let study: Study = serde_json::from_slice(bytes)
        .map_err(|e| format!("Invalid pilot at line {}, column {}", e.line(), e.column()))?;
    if study.version != 1 || study.pairs.is_empty() {
        return Err("Expected a version 1 pilot with paired runs".into());
    }
    let mut groups: BTreeMap<&str, Vec<&Pair>> = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut blockers = BTreeSet::new();
    for pair in &study.pairs {
        if pair.layout.trim().is_empty()
            || pair.case.trim().is_empty()
            || !study.expected.contains_key(&pair.case)
        {
            return Err(
                "Every pair needs a layout and a case with an independent expectation".into(),
            );
        }
        for run in [&pair.candidate, &pair.reference] {
            if run.id.trim().is_empty()
                || !ids.insert(&run.id)
                || run.duration_ms == 0
                || run.fixture.trim().is_empty()
            {
                return Err(
                    "Expected unique run IDs, positive durations and a fixture revision".into(),
                );
            }
        }
        if pair.candidate.fixture != pair.reference.fixture {
            blockers.insert("Fixtures differ within a pair");
        }
        groups.entry(&pair.layout).or_default().push(pair);
    }
    if groups.len() < 2 {
        blockers.insert("Measure at least two layouts");
    }
    if study.authoring_ms.unwrap_or_default() == 0 || study.repair_ms.unwrap_or_default() == 0 {
        blockers.insert("Measure authoring and repair time");
    }
    let mut layouts = BTreeMap::new();
    for (layout, pairs) in groups {
        if pairs.len() < 30 {
            blockers.insert("Collect at least 30 pairs per layout");
        }
        if pairs
            .windows(2)
            .any(|w| w[0].candidate_first == w[1].candidate_first)
        {
            blockers.insert("Alternate runner order per layout");
        }
        for expected in [Verdict::Pass, Verdict::Fail] {
            if !pairs.iter().any(|p| study.expected[&p.case] == expected) {
                blockers.insert("Include controls and seeded failures on every layout");
            }
        }
        if study
            .expected
            .keys()
            .any(|case| !pairs.iter().any(|p| &p.case == case))
        {
            blockers.insert("Run each declared case on each layout");
        }
        let candidate = metrics(
            pairs
                .iter()
                .map(|p| (&p.candidate, study.expected[&p.case])),
        );
        let reference = metrics(
            pairs
                .iter()
                .map(|p| (&p.reference, study.expected[&p.case])),
        );
        if candidate.false_passes > 0 {
            blockers.insert("Candidate passed a seeded or uncertain case");
        }
        if candidate.wrong_targets > 0 || candidate.duplicate_inputs > 0 {
            blockers.insert("Wrong target or duplicate input");
        }
        if candidate.unverified_inputs > 0 {
            blockers.insert("Verify candidate targets and input counts");
        }
        if candidate.mismatches > 0 {
            blockers.insert("Review candidate verdict mismatches");
        }
        layouts.insert(
            layout.to_owned(),
            Layout {
                pairs: pairs.len(),
                reference,
                candidate,
            },
        );
    }
    Ok(Report {
        layouts,
        blockers,
        authoring_ms: study.authoring_ms,
        repair_ms: study.repair_ms,
    })
}
