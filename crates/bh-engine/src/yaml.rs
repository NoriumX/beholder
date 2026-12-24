use crate::{Plan, LIMIT};
use saphyr::{LoadableYamlNode, Scalar, ScanError, Yaml};
use saphyr_parser::{Event, Parser};
use serde_json::{json, Value};

fn location(error: ScanError) -> String {
    format!(
        "Invalid YAML at line {}, column {}",
        error.marker().line(),
        error.marker().col() + 1
    )
}

fn convert(node: Yaml<'_>) -> Result<Value, String> {
    match node {
        Yaml::Value(Scalar::Null) => Ok(Value::Null),
        Yaml::Value(Scalar::String(s)) => Ok(Value::String(s.into_owned())),
        Yaml::Value(Scalar::Boolean(b)) => Ok(Value::Bool(b)),
        Yaml::Value(Scalar::Integer(i)) => Ok(Value::from(i)),
        Yaml::Sequence(items) => items
            .into_iter()
            .map(convert)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Yaml::Mapping(entries) => {
            let mut object = serde_json::Map::new();
            for (key, value) in entries {
                let Yaml::Value(Scalar::String(key)) = key else {
                    return Err("YAML keys must be strings".into());
                };
                object.insert(key.into_owned(), convert(value)?);
            }
            Ok(Value::Object(object))
        }
        _ => Err("Use plain mappings, lists, strings, booleans and integers".into()),
    }
}

fn parse(source: &str) -> Result<Value, String> {
    if source.len() > LIMIT {
        return Err("YAML exceeds 4 MiB".into());
    }
    let mut depth = 0usize;
    for (index, event) in Parser::new_from_str(source).enumerate() {
        if index >= 100_000 {
            return Err("Too many YAML nodes".into());
        }
        let (event, _) = event.map_err(location)?;
        match event {
            Event::Alias(_) => return Err("YAML aliases are unsupported".into()),
            Event::SequenceStart(0, None) | Event::MappingStart(0, None) => {
                depth += 1;
                if depth > 40 {
                    return Err("YAML nesting exceeds the limit".into());
                }
            }
            Event::SequenceEnd | Event::MappingEnd => depth = depth.saturating_sub(1),
            Event::Scalar(_, _, 0, None) => {}
            Event::SequenceStart(..) | Event::MappingStart(..) | Event::Scalar(..) => {
                return Err("YAML tags and anchors are unsupported".into())
            }
            _ => {}
        }
    }
    let mut documents = Yaml::load_from_str(source).map_err(location)?;
    if documents.len() != 1 {
        return Err("Expected one YAML document".into());
    }
    convert(documents.remove(0))
}

fn normalize_steps(value: &mut Value) -> Result<(), String> {
    for step in value.as_array_mut().ok_or("Expected a sequence of steps")? {
        let object = step.as_object_mut().ok_or("Each step must be a mapping")?;
        for key in ["tap", "type", "run"] {
            if let Some(argument) = object.remove(key) {
                if object.contains_key("action") {
                    return Err("Only one action is allowed per step".into());
                }
                let action = if key == "type" {
                    let target = object
                        .remove("into")
                        .ok_or("Text input needs an into target")?;
                    json!({"type":{"into":target,"text":argument}})
                } else {
                    json!({(key):argument})
                };
                object.insert("action".into(), action);
            }
        }
    }
    Ok(())
}

fn normalize_plan(value: &mut Value) -> Result<(), String> {
    let plan = value.as_object_mut().ok_or("Expected a plan mapping")?;
    normalize_steps(plan.get_mut("steps").ok_or("Missing steps")?)?;
    if let Some(flows) = plan.get_mut("flows") {
        for steps in flows
            .as_object_mut()
            .ok_or("Expected a flows mapping")?
            .values_mut()
        {
            normalize_steps(steps)?;
        }
    }
    Ok(())
}

pub fn plan(source: &str) -> Result<Plan, String> {
    let mut value = parse(source)?;
    normalize_plan(&mut value)?;
    let plan: Plan =
        serde_json::from_value(value).map_err(|_| "Invalid plan fields or action types")?;
    plan.compile()?;
    Ok(plan)
}

pub fn trace(source: &str) -> Result<String, String> {
    let mut value = parse(source)?;
    if let Some(plan) = value.get_mut("plan") {
        normalize_plan(plan)?;
    }
    let output = value.to_string();
    if output.len() > LIMIT {
        return Err("Converted trace exceeds 4 MiB".into());
    }
    Ok(output)
}

fn write_steps(out: &mut String, steps: &[crate::Step], indent: &str) {
    use crate::Action;
    use std::fmt::Write;
    if steps.is_empty() {
        out.push_str(" []\n");
        return;
    }
    out.push('\n');
    for step in steps {
        match &step.action {
            Action::Tap(id) => writeln!(out, "{indent}- tap: {}", json!(id)),
            Action::Run(id) => writeln!(out, "{indent}- run: {}", json!(id)),
            Action::Type { into, text } => writeln!(
                out,
                "{indent}- type: {}\n{indent}  into: {}",
                json!(text),
                json!(into)
            ),
        }
        .unwrap();
        if let Some(note) = &step.note {
            writeln!(out, "{indent}  note: {}", json!(note)).unwrap();
        }
        for (name, facts) in [
            ("when", &step.when),
            ("before", &step.before),
            ("expect", &step.expect),
            ("reject", &step.reject),
        ] {
            if !facts.is_empty() {
                writeln!(out, "{indent}  {name}: {}", json!(facts)).unwrap();
            }
        }
        if let Some(order) = &step.order {
            writeln!(out, "{indent}  order: {}", json!(order)).unwrap();
        }
    }
}

pub fn write_plan(value: &Plan) -> Result<String, String> {
    use std::fmt::Write;
    value.compile()?;
    let mut out = format!(
        "name: {}\nmode: {}\ndeadlineMs: {}\n",
        json!(&value.name),
        json!(value.mode).as_str().unwrap(),
        value.deadline_ms
    );
    if !value.before.is_empty() {
        writeln!(out, "before: {}", json!(&value.before)).unwrap();
    }
    if !value.flows.is_empty() {
        out.push_str("flows:\n");
        for (name, steps) in &value.flows {
            write!(out, "  {}:", json!(name)).unwrap();
            write_steps(&mut out, steps, "    ");
        }
    }
    out.push_str("steps:");
    write_steps(&mut out, &value.steps, "  ");
    writeln!(out, "expect: {}", json!(&value.expect)).unwrap();
    if json!(plan(&out)?) != json!(value) {
        return Err("Formatting would change this plan".into());
    }
    Ok(out)
}
