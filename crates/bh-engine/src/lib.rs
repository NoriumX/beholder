pub mod argent;
mod drive;
pub mod effects;
pub use drive::{drive, drive_until_stopped, Driver, Run};
pub mod pilot;
mod plan;
mod replay;
pub mod yaml;

pub use plan::{Action, Fact, Facts, Mode, Plan, Step};
pub use replay::{replay, Ack, Attempt, Decision, Observation, Trace, Verdict};

pub const LIMIT: usize = 4 * 1024 * 1024;

pub fn replay_json(bytes: &[u8]) -> Result<Decision, String> {
    replay_recording(bytes, None)
}

pub fn replay_recording(bytes: &[u8], plan: Option<Plan>) -> Result<Decision, String> {
    if bytes.len() > LIMIT {
        return Err("Trace exceeds 4 MiB".into());
    }
    let trace: Trace = if let Some(plan) = plan {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Recording {
            version: u8,
            initial: Facts,
            attempts: Vec<Attempt>,
            complete: bool,
        }
        let recording: Recording = serde_json::from_slice(bytes)
            .map_err(|_| "Expected a recording without an embedded plan")?;
        Trace {
            version: recording.version,
            plan,
            initial: recording.initial,
            attempts: recording.attempts,
            complete: recording.complete,
        }
    } else {
        serde_json::from_slice(bytes)
            .map_err(|e| format!("Invalid trace at line {}, column {}", e.line(), e.column()))?
    };
    replay(&trace)
}
