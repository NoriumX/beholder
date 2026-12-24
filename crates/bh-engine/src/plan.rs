use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Fact {
    Flag(bool),
    Integer(i64),
    Text(String),
}

pub type Facts = BTreeMap<String, Fact>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Regression,
    Ensure,
    Inspect,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Tap(String),
    Type { into: String, text: String },
    Run(String),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub action: Action,
    #[serde(default)]
    pub when: Facts,
    #[serde(default)]
    pub before: Facts,
    #[serde(default)]
    pub expect: Facts,
    #[serde(default, skip_serializing_if = "Facts::is_empty")]
    pub reject: Facts,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<crate::effects::OrderCheck>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Plan {
    pub name: String,
    pub mode: Mode,
    #[serde(default)]
    pub before: Facts,
    pub steps: Vec<Step>,
    pub expect: Facts,
    #[serde(default)]
    pub flows: BTreeMap<String, Vec<Step>>,
    #[serde(default = "deadline")]
    pub deadline_ms: u64,
}

fn deadline() -> u64 {
    25_000
}

fn validate_keys(facts: &Facts) -> Result<(), String> {
    if facts.keys().any(|key| key.trim().is_empty()) {
        return Err("An observation name cannot be blank".into());
    }
    Ok(())
}

impl Plan {
    pub fn compile(&self) -> Result<Vec<&Step>, String> {
        if self.name.trim().is_empty() || self.expect.is_empty() {
            return Err("A plan needs a name and final expectations".into());
        }
        if !(1..=120_000).contains(&self.deadline_ms) {
            return Err("Step deadline must be between 1 and 120000 ms".into());
        }
        validate_keys(&self.before)?;
        validate_keys(&self.expect)?;
        if self.mode == Mode::Regression && self.before.is_empty() {
            return Err("A regression needs a starting condition".into());
        }
        if self.mode == Mode::Inspect && !self.steps.is_empty() {
            return Err("Inspection plans cannot send input".into());
        }
        let mut result = Vec::new();
        let mut budget = 1024;
        self.expand(&self.steps, &mut Vec::new(), &mut budget, &mut result)?;
        if self.mode == Mode::Regression && result.is_empty() {
            return Err("A regression needs an action".into());
        }
        Ok(result)
    }

    fn expand<'a>(
        &'a self,
        steps: &'a [Step],
        stack: &mut Vec<&'a str>,
        budget: &mut usize,
        result: &mut Vec<&'a Step>,
    ) -> Result<(), String> {
        for step in steps {
            *budget = budget
                .checked_sub(1)
                .ok_or("Plan expansion exceeds 1024 steps")?;
            validate_keys(&step.when)?;
            validate_keys(&step.before)?;
            validate_keys(&step.expect)?;
            validate_keys(&step.reject)?;
            if let Some(order) = &step.order {
                order.validate()?;
            }
            let target = match &step.action {
                Action::Tap(id) => id,
                Action::Type { into, .. } => into,
                Action::Run(id) => {
                    if step.order.is_some()
                        || !step.when.is_empty()
                        || !step.before.is_empty()
                        || !step.expect.is_empty()
                        || !step.reject.is_empty()
                    {
                        return Err("Put conditions on the actions inside a shared flow".into());
                    }
                    if stack.len() >= 16 || stack.contains(&id.as_str()) {
                        return Err("Recursive or excessively nested shared flow".into());
                    }
                    let flow = self
                        .flows
                        .get(id)
                        .filter(|f| !f.is_empty())
                        .ok_or("Missing or empty shared flow")?;
                    stack.push(id);
                    self.expand(flow, stack, budget, result)?;
                    stack.pop();
                    continue;
                }
            };
            if target.trim().is_empty() {
                return Err("Every input needs a target".into());
            }
            result.push(step);
        }
        Ok(())
    }
}
