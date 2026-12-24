use crate::{Ack, Action, Driver, Fact, Facts, Plan, LIMIT};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn command(binary: &str, args: &[&str], until: Instant) -> Result<String, String> {
    if Instant::now() >= until {
        return Err(format!("{binary} deadline expired"));
    }
    let mut child = Command::new(binary)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{binary}: {e}"))?;
    fn read(stream: impl Read + Send + 'static) -> std::thread::JoinHandle<Result<String, String>> {
        std::thread::spawn(move || {
            let mut text = String::new();
            stream
                .take(LIMIT as u64 + 1)
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            if text.len() > LIMIT {
                return Err("Driver output exceeds 4 MiB".into());
            }
            Ok(text)
        })
    }
    let out = read(child.stdout.take().unwrap());
    let err = read(child.stderr.take().unwrap());
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{binary} timed out"));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let output = out.join().map_err(|_| "Could not read driver output")??;
    let error = err.join().map_err(|_| "Could not read driver error")??;
    if !status.success() {
        return Err(format!("{binary} exited with {status}\n{output}{error}"));
    }
    Ok(output)
}

#[derive(Clone, Debug, PartialEq)]
struct Node {
    label: String,
    point: Option<(f64, f64)>,
}

fn nodes(description: &str) -> BTreeMap<String, Option<Node>> {
    let mut found = BTreeMap::new();
    for line in description.lines() {
        let Some((prefix, rest)) = line.rsplit_once(" id=\"") else {
            continue;
        };
        let Some((id, tail)) = rest.split_once('"') else {
            continue;
        };
        let Some((_, label)) = prefix.trim_start().split_once(' ') else {
            continue;
        };
        let Ok(label) = serde_json::from_str::<String>(label) else {
            continue;
        };
        let point = tail.rsplit_once(" @(").and_then(|(attrs, point)| {
            if !attrs.split(['[', ',', ']']).any(|item| item == "clickable") {
                return None;
            }
            let (x, y) = point.strip_suffix(')')?.split_once(',')?;
            let (x, y) = (x.parse::<f64>().ok()?, y.parse::<f64>().ok()?);
            (x > 0.0 && x < 1.0 && y > 0.0 && y < 1.0).then_some((x, y))
        });
        found
            .entry(id.to_string())
            .and_modify(|value| *value = None)
            .or_insert(Some(Node { label, point }));
    }
    found
}

fn check_focus(text: &str, app: &str) -> Result<(), String> {
    let mut primary = false;
    let mut matched = false;
    let mut evidence = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(display) = line.strip_prefix("Display: mDisplayId=") {
            primary = display.split_whitespace().next() == Some("0");
            evidence.push(line);
        }
        if let Some(focus) = line.strip_prefix("mCurrentFocus=") {
            evidence.push(line);
            if focus == "null" {
                continue;
            }
            if !primary
                || matched
                || !focus.split_whitespace().any(|field| {
                    field
                        .split_once('/')
                        .is_some_and(|(package, _)| package == app)
                })
            {
                matched = false;
                break;
            }
            matched = true;
        }
    }
    if matched {
        Ok(())
    } else {
        Err(format!(
            "Expected {app} on the primary display. adb reported\n{}",
            evidence.join("\n")
        ))
    }
}

pub struct Argent<'a> {
    serial: &'a str,
    app: &'a str,
    keys: BTreeSet<String>,
    screen: BTreeMap<String, Option<Node>>,
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

impl<'a> Argent<'a> {
    pub fn new(serial: &'a str, app: &'a str) -> Result<Self, String> {
        if serial
            .strip_prefix("emulator-")
            .is_none_or(|port| port.parse::<u16>().is_err())
            || !identifier(app)
            || !app.contains('.')
        {
            return Err("Specify one Android emulator serial and package".into());
        }
        Ok(Self {
            serial,
            app,
            keys: BTreeSet::new(),
            screen: BTreeMap::new(),
        })
    }

    fn focus(&self, until: Instant) -> Result<(), String> {
        let text = command(
            "adb",
            &["-s", self.serial, "shell", "dumpsys", "window", "displays"],
            until,
        )?;
        check_focus(&text, self.app)
    }

    fn invoke(&self, name: &str, extra: &[&str], until: Instant) -> Result<Value, String> {
        let mut args = vec!["run", name, "--udid", self.serial, "--json"];
        args.extend_from_slice(extra);
        let output = command("argent", &args, until)?;
        let value: Value = serde_json::from_str(&output).map_err(|_| "Invalid Argent response")?;
        if let Some(error) = value.get("error") {
            return Err(error.to_string());
        }
        Ok(value)
    }
}

impl Driver for Argent<'_> {
    fn preflight(&mut self, plan: &Plan) -> Result<(), String> {
        let mut conditions = vec![&plan.before, &plan.expect];
        for step in plan.compile()? {
            if !matches!(&step.action,Action::Tap(id) if identifier(id)) {
                return Err("Argent pilot only supports taps by stable id".into());
            }
            conditions.extend([&step.when, &step.before, &step.expect, &step.reject]);
        }
        for facts in conditions {
            for (key, value) in facts {
                if !matches!(value, Fact::Text(_))
                    || !key.strip_prefix("text.").is_some_and(identifier)
                {
                    return Err(format!(
                        "Unsupported evidence {key}. Use text.<id> with a string value"
                    ));
                }
                self.keys.insert(key.clone());
            }
        }
        Ok(())
    }

    fn observe(&mut self, until: Instant) -> Result<Facts, String> {
        self.focus(until)?;
        let value = self.invoke("describe", &[], until)?;
        self.screen = nodes(
            value["description"]
                .as_str()
                .ok_or("Missing Android description")?,
        );
        self.focus(until)?;
        Ok(self
            .keys
            .iter()
            .filter_map(|key| {
                let node = self.screen.get(key.strip_prefix("text.")?)?.as_ref()?;
                Some((key.clone(), Fact::Text(node.label.clone())))
            })
            .collect())
    }

    fn send(&mut self, action: &Action, until: Instant) -> Result<Ack, String> {
        self.send_checked(action, until, || Ok(()))
    }
}

#[derive(Clone, PartialEq)]
pub struct TapTarget {
    pub label: String,
    pub point: (f64, f64),
}

impl Argent<'_> {
    pub fn target(&self, id: &str) -> Result<TapTarget, String> {
        self.screen
            .get(id)
            .and_then(Option::as_ref)
            .filter(|node| identifier(id) && !node.label.trim().is_empty())
            .and_then(|node| {
                Some(TapTarget {
                    label: node.label.clone(),
                    point: node.point?,
                })
            })
            .ok_or_else(|| "Select one labeled, clickable target with a unique ID".to_string())
    }

    pub fn send_checked(
        &mut self,
        action: &Action,
        until: Instant,
        authorize: impl FnOnce() -> Result<(), String>,
    ) -> Result<Ack, String> {
        let Action::Tap(id) = action else {
            return Ok(Ack::Rejected);
        };
        let (x, y) = self
            .screen
            .remove(id)
            .flatten()
            .and_then(|node| node.point)
            .ok_or_else(|| format!("No unique clickable target for {id}"))?;
        self.focus(until)?;
        authorize()?;
        let result = self.invoke(
            "gesture-tap",
            &["--x", &x.to_string(), "--y", &y.to_string()],
            until,
        )?;
        Ok(if result["tapped"] == true {
            Ack::Confirmed
        } else {
            Ack::Unknown
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_idle_secondary_display_does_not_mask_the_primary_focus() {
        let primary =
            "Display: mDisplayId=0 (organized)\nmCurrentFocus=Window{1 u0 dev.example/.Main}";
        let blank = "Display: mDisplayId=2\nmCurrentFocus=null";
        let both = format!("{blank}\n{primary}");
        assert!(check_focus(&both, "dev.example").is_ok());
        assert!(check_focus(&both, "dev.other").is_err());
        assert!(check_focus(
            &both.replace("null", "Window{1 u0 dev.example/.Main}"),
            "dev.example"
        )
        .is_err());
        assert!(check_focus(blank, "dev.example").is_err());
    }

    #[test]
    fn only_unique_clickable_targets_inside_the_screen_are_eligible() {
        let tree = nodes(
            r#"  ViewGroup "Two items" id="two" [clickable] @(0.5,0.22)
  StaticText "Cart 1 / 50" id="total" @(0.5,0.099)
  ViewGroup "Same" id="same" [clickable] @(0.1,0.2)
  ViewGroup "Same" id="same" [clickable] @(0.1,0.3)
  ViewGroup "Off-screen" id="off" [clickable] @(1.1,0.3)"#,
        );
        assert_eq!(tree["two"].as_ref().unwrap().point, Some((0.5, 0.22)));
        assert_eq!(tree["total"].as_ref().unwrap().label, "Cart 1 / 50");
        assert!(tree["total"].as_ref().unwrap().point.is_none());
        assert!(tree["off"].as_ref().unwrap().point.is_none());
        assert!(tree["same"].is_none());
        let mut driver = Argent::new("emulator-5554", "dev.example").unwrap();
        driver.screen = tree;
        let target = driver.target("two").unwrap();
        assert_eq!(target.label, "Two items");
        for id in ["same", "total", "off", "absent"] {
            assert!(driver.target(id).is_err());
        }
        driver
            .screen
            .get_mut("two")
            .unwrap()
            .as_mut()
            .unwrap()
            .point = Some((0.5, 0.45));
        assert!(driver.target("two").unwrap() != target);
        assert!(Argent::new("any", "dev.example").is_err());
    }
}
