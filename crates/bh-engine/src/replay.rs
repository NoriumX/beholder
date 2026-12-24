use crate::{Action, Facts, Mode, Plan};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Trace {
    pub version: u8,
    pub plan: Plan,
    pub initial: Facts,
    pub attempts: Vec<Attempt>,
    pub complete: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Attempt {
    pub at_ms: u64,
    pub action: Action,
    pub ack: Ack,
    pub observations: Vec<Observation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<crate::effects::Effects>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Observation {
    pub at_ms: u64,
    pub facts: Facts,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Ack {
    Confirmed,
    Rejected,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Pass,
    Fail,
    Inconclusive,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub verdict: Verdict,
    pub reason: &'static str,
    pub step: Option<usize>,
    pub confirmed: usize,
    pub skipped: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alignment: Vec<Option<usize>>,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub timeline: Vec<crate::effects::Timeline>,
}

#[derive(PartialEq)]
enum Match {
    Yes,
    No,
    Missing,
}

fn compare(expected: &Facts, observed: &Facts) -> Match {
    let mut result = Match::Yes;
    for (key, value) in expected {
        match observed.get(key) {
            Some(actual) if actual != value => return Match::No,
            None => result = Match::Missing,
            _ => {}
        }
    }
    result
}

pub fn replay(trace: &Trace) -> Result<Decision, String> {
    evaluate(trace, &mut Pending::Stop)
}

pub(crate) enum Pending {
    Act(Action),
    Observe,
    Stop,
}

pub(crate) fn evaluate(trace: &Trace, pending: &mut Pending) -> Result<Decision, String> {
    use Verdict::*;
    if trace.version != 1 {
        return Err("Unsupported trace version".into());
    }
    let plan = &trace.plan;
    let steps = plan.compile()?;
    let mut facts = &trace.initial;
    let mut clock = 0;
    let mut confirmed = 0;
    let mut skipped = 0;
    let align = plan.steps.iter().any(|s| matches!(s.action, Action::Run(_)) || !s.when.is_empty());
    let mut alignment = Vec::new();
    let mut step = None;
    let mut timeline = Vec::new();
    let mut evidence = crate::effects::Evidence::default();
    macro_rules! decide {
        ($verdict:expr, $reason:expr) => {
            return Ok(Decision {
                verdict: $verdict,
                reason: $reason,
                step,
                confirmed,
                skipped,
                alignment,
                elapsed_ms: clock,
                timeline,
            })
        };
    }
    match compare(&plan.before, facts) {
        Match::Missing => decide!(Inconclusive, "Starting evidence is missing"),
        Match::No => decide!(Fail, "Starting conditions did not hold"),
        Match::Yes => {}
    }
    if plan.mode == Mode::Regression {
        match compare(&plan.expect, facts) {
            Match::Yes => decide!(Fail, "The goal already held before the first action"),
            Match::Missing => decide!(Inconclusive, "The initial goal state is unknown"),
            Match::No => {}
        }
    }
    let already_met = plan.mode == Mode::Ensure && compare(&plan.expect, facts) == Match::Yes;
    for (index, planned) in steps.iter().enumerate() {
        if already_met {
            break;
        }
        step = Some(index + 1);
        match compare(&planned.when, facts) {
            Match::No => {
                skipped += 1;
                if align {
                    alignment.push(None);
                }
                continue;
            }
            Match::Missing => decide!(Inconclusive, "The optional action cannot be resolved"),
            Match::Yes => {}
        }
        match compare(&planned.before, facts) {
            Match::No => decide!(Fail, "The action precondition did not hold"),
            Match::Missing => decide!(Inconclusive, "Action precondition evidence is missing"),
            Match::Yes => {}
        }
        let Some(attempt) = trace.attempts.get(confirmed) else {
            if trace.complete {
                decide!(Fail, "A required action did not occur");
            }
            *pending = Pending::Act(planned.action.clone());
            decide!(Inconclusive, "Recording ended before the next action");
        };
        if attempt.at_ms < clock {
            return Err("Action timestamps must be ordered".into());
        }
        let previous = clock;
        clock = attempt.at_ms;
        if attempt.action != planned.action {
            decide!(Fail, "Unexpected input or target");
        }
        if align {
            alignment.push(Some(confirmed + 1));
        }
        match attempt.ack {
            Ack::Rejected => decide!(Fail, "The driver rejected the action"),
            Ack::Unknown => decide!(
                Inconclusive,
                "Unconfirmed input. Inspect the device before another action"
            ),
            Ack::Confirmed => confirmed += 1,
        }
        if attempt.observations.is_empty() {
            decide!(Inconclusive, "No state was recorded after the action");
        }
        let mut unknown_rejection = false;
        for observation in &attempt.observations {
            if observation.at_ms < clock {
                return Err("Observation timestamps must be ordered".into());
            }
            clock = observation.at_ms;
            if clock - attempt.at_ms > plan.deadline_ms {
                decide!(Inconclusive, "Observation arrived after the step deadline");
            }
            facts = &observation.facts;
            if !planned.reject.is_empty() {
                match compare(&planned.reject, facts) {
                    Match::Yes => decide!(Fail, "A forbidden state was observed"),
                    Match::Missing => unknown_rejection = true,
                    Match::No => {}
                }
            }
        }
        if unknown_rejection {
            decide!(Inconclusive, "Missing evidence for a forbidden state check");
        }
        if let Some(check) = &planned.order {
            let (entry, problem) = crate::effects::audit(
                &mut evidence,
                check,
                attempt.effects.as_ref(),
                index + 1,
                attempt.at_ms,
                previous,
                clock,
            );
            timeline.push(entry);
            if let Some((verdict, reason)) = problem {
                decide!(verdict, reason);
            }
        } else if attempt.effects.is_some() {
            return Err("Order evidence requires an order check".into());
        }
        match compare(&planned.expect, facts) {
            Match::No if trace.complete || trace.attempts.len() > confirmed => {
                decide!(Fail, "Step expectations did not hold together")
            }
            Match::No | Match::Missing => {
                *pending = Pending::Observe;
                decide!(Inconclusive, "Step evidence is incomplete")
            }
            Match::Yes => {}
        }
    }
    step = None;
    if trace.attempts.len() > confirmed {
        decide!(Fail, "Extra input occurred");
    }
    if !trace.complete {
        if confirmed > 0 && compare(&plan.expect, facts) != Match::Yes {
            *pending = Pending::Observe;
        }
        decide!(Inconclusive, "Recording is incomplete");
    }
    if plan.mode == Mode::Regression && confirmed == 0 {
        decide!(Fail, "No regression action occurred");
    }
    match compare(&plan.expect, facts) {
        Match::Missing => decide!(Inconclusive, "Final evidence is missing"),
        Match::No => decide!(Fail, "Final expectations did not hold together"),
        Match::Yes => decide!(Pass, "Final expectations held together"),
    }
}
