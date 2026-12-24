use super::{Mode, Module};
use bh_engine::{Action, Fact, Facts, Plan, Step};

fn add(facts: &mut Facts, key: String, fact: Fact) -> Result<(), String> {
    if facts
        .insert(key, fact.clone())
        .is_some_and(|old| old != fact)
    {
        return Err("Conflicting catalog checks at the same action boundary".into());
    }
    Ok(())
}

impl Module {
    pub fn replay_plan(&self, id: &str) -> Result<Plan, String> {
        if self.fresh_install.is_some() {
            return Err("Offline replay does not support fresh installs".into());
        }
        let case = self
            .scenarios
            .iter()
            .find(|s| s.id == id)
            .ok_or("Unknown scenario")?;
        self.compile(case)?;
        let mut steps = Vec::new();
        let mut pending = Facts::new();
        for id in &case.actions {
            let action = self
                .actions
                .iter()
                .find(|a| a.id == *id)
                .ok_or("Unknown action")?;
            for check in &action.steps {
                let target = &check.visible;
                add(&mut pending, format!("visible.{target}"), Fact::Flag(true))?;
                let value = check
                    .equals_var
                    .as_ref()
                    .and_then(|k| case.values.get(k))
                    .or(check.equals.as_ref());
                if let Some(text) = value {
                    add(
                        &mut pending,
                        format!("text.{target}"),
                        Fact::Text(text.clone()),
                    )?;
                }
                let input = if check.tap {
                    Action::Tap(target.clone())
                } else if let Some(key) = &check.type_var {
                    Action::Type {
                        into: target.clone(),
                        text: case.values.get(key).ok_or("Missing input")?.clone(),
                    }
                } else {
                    continue;
                };
                steps.push(Step {
                    action: input,
                    when: Facts::new(),
                    before: std::mem::take(&mut pending),
                    expect: Facts::new(),
                    reject: Facts::new(),
                    note: Some(action.name.clone()),
                    order: None,
                });
            }
        }
        let plan = Plan {
            name: case.name.clone(),
            mode: if case.mode == Mode::Inspect {
                bh_engine::Mode::Inspect
            } else {
                bh_engine::Mode::Regression
            },
            before: steps.first().map(|s| s.before.clone()).unwrap_or_default(),
            steps,
            expect: pending,
            flows: Default::default(),
            deadline_ms: 25_000,
        };
        plan.compile()?;
        Ok(plan)
    }
}
