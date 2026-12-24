use crate::replay::{evaluate, Pending};
use crate::{replay, Ack, Action, Attempt, Decision, Facts, Observation, Plan, Trace};
use serde::Serialize;
use std::time::{Duration, Instant};

pub trait Driver {
    fn preflight(&mut self, plan: &Plan) -> Result<(), String>;
    fn observe(&mut self, until: Instant) -> Result<Facts, String>;
    fn send(&mut self, action: &Action, until: Instant) -> Result<Ack, String>;
}

#[derive(Debug, Serialize)]
pub struct Run {
    pub trace: Trace,
    pub decision: Decision,
    pub diagnostic: Option<String>,
}

pub fn drive(plan: Plan, driver: &mut impl Driver) -> Result<Run, String> {
    drive_until_stopped(plan, driver, || false)
}

pub fn drive_until_stopped(
    plan: Plan,
    driver: &mut impl Driver,
    mut stopped: impl FnMut() -> bool,
) -> Result<Run, String> {
    if plan.compile()?.iter().any(|s| s.order.is_some()) {
        return Err(
            "Live UI driver requires an external HTTP and SQLite observer for order checks".into(),
        );
    }
    driver.preflight(&plan)?;
    let timeout = Duration::from_millis(plan.deadline_ms);
    let start = Instant::now();
    let mut until = start + timeout;
    let initial = driver.observe(until)?;
    if Instant::now() > until {
        return Err("Starting evidence arrived too late".into());
    }
    let mut trace = Trace {
        version: 1,
        plan,
        initial,
        attempts: Vec::new(),
        complete: false,
    };
    let mut diagnostic = None;
    let elapsed = || start.elapsed().as_millis() as u64;
    loop {
        if stopped() {
            diagnostic = Some("Stopped before the next action".into());
            break;
        }
        let mut pending = Pending::Stop;
        evaluate(&trace, &mut pending)?;
        match pending {
            Pending::Stop => {
                trace.complete = true;
                break;
            }
            Pending::Act(action) => {
                let at_ms = elapsed();
                until = Instant::now() + timeout;
                let ack = driver.send(&action, until).unwrap_or_else(|error| {
                    diagnostic = Some(error);
                    Ack::Unknown
                });
                trace.attempts.push(Attempt {
                    at_ms,
                    action,
                    ack,
                    observations: Vec::new(),
                    effects: None,
                });
            }
            Pending::Observe => {
                let remaining = until.saturating_duration_since(Instant::now());
                if remaining <= Duration::from_millis(100) {
                    std::thread::sleep(remaining);
                    trace.complete = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let attempt = trace.attempts.last_mut().ok_or("Missing input")?;
        if attempt.ack == Ack::Rejected {
            break;
        }
        if attempt.ack == Ack::Unknown {
            until = Instant::now() + timeout;
        }
        match driver.observe(until) {
            Ok(facts) => {
                attempt.observations.push(Observation {
                    at_ms: elapsed(),
                    facts,
                });
                if attempt.ack == Ack::Unknown || Instant::now() > until {
                    break;
                }
            }
            Err(error) => {
                diagnostic = Some(match diagnostic {
                    Some(message) => format!("{message}\n{error}"),
                    None => error,
                });
                break;
            }
        }
    }
    Ok(Run {
        decision: replay(&trace)?,
        trace,
        diagnostic,
    })
}
