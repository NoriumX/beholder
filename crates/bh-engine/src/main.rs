use bh_engine::argent;
use bh_engine::{replay_recording, yaml, Decision, Verdict, LIMIT};
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

fn read(path: &Path) -> Result<String, String> {
    let input: Box<dyn Read> = if path == Path::new("-") {
        Box::new(std::io::stdin())
    } else {
        Box::new(std::fs::File::open(path).map_err(|e| e.to_string())?)
    };
    let mut data = String::new();
    input
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > LIMIT {
        return Err("Input exceeds 4 MiB".into());
    }
    Ok(data)
}

fn run(args: Vec<std::ffi::OsString>) -> Result<Decision, String> {
    if let [cmd, file, serial_flag, serial, app_flag, app] = args.as_slice() {
        if cmd == "live" && serial_flag == "--serial" && app_flag == "--app" {
            let plan = yaml::plan(&read(Path::new(file))?)?;
            let mut driver = argent::Argent::new(
                serial.to_str().ok_or("Invalid serial")?,
                app.to_str().ok_or("Invalid package")?,
            )?;
            let run = bh_engine::drive(plan, &mut driver)?;
            println!(
                "{}",
                serde_json::json!({"trace":run.trace,"diagnostic":run.diagnostic})
            );
            return Ok(run.decision);
        }
    }
    let (path, plan) = match args.as_slice() {
        [cmd, trace] if cmd == "replay" => (Path::new(trace), None),
        [cmd, trace, flag, plan]
            if cmd == "replay" && flag == "--plan" && (plan != "-" || trace != "-") =>
        {
            (Path::new(trace), Some(yaml::plan(&read(Path::new(plan))?)?))
        }
        _ => {
            return Err(
                "Usage: bh-engine replay <trace.json|trace.yaml|-> [--plan test.yaml] or bh-engine plan test.yaml or bh-engine live test.yaml --serial emulator-PORT --app PACKAGE".into(),
            )
        }
    };
    let mut data = read(path)?;
    if matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("yaml" | "yml")
    ) {
        data = yaml::trace(&data)?;
    }
    replay_recording(data.as_bytes(), plan)
}

fn execute() -> Result<ExitCode, String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [cmd, path] = args.as_slice() {
        if cmd == "plan" {
            let plan = yaml::plan(&read(Path::new(path))?)?;
            let mut expanded = serde_json::json!(plan);
            expanded["steps"] = serde_json::json!(plan.compile()?);
            expanded["flows"] = serde_json::json!({});
            println!("{expanded}");
            return Ok(ExitCode::SUCCESS);
        }
        if cmd == "pilot" {
            let report = bh_engine::pilot::pilot(read(Path::new(path))?.as_bytes())?;
            println!("{}", serde_json::json!(report));
            return Ok(ExitCode::from(if report.blockers.is_empty() {
                0
            } else {
                2
            }));
        }
    }
    let decision = run(args)?;
    println!("{}", serde_json::json!(decision));
    Ok(ExitCode::from(match decision.verdict {
        Verdict::Pass => 0,
        Verdict::Fail => 1,
        Verdict::Inconclusive => 2,
    }))
}

fn main() -> ExitCode {
    match execute() {
        Ok(code) => code,
        Err(error) => {
            println!("{}", serde_json::json!({"error":error}));
            ExitCode::from(3)
        }
    }
}
