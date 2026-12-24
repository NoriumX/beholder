use bh_device::CommandRunner;
use std::io::BufRead;
use std::path::PathBuf;

pub const FLAG: &str = "--guardian";
pub const COMPANION_FLAG: &str = "--companion";
pub const STOP_LINE: &str = "stop";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub serial: String,
    pub dir: PathBuf,
    pub ports: Vec<u16>,
    pub companion: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgsError {
    MissingSerial,
    MissingDir,
    MissingPorts,
    InvalidPort(String),
}

impl std::fmt::Display for ArgsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ArgsError::MissingSerial => write!(f, "missing device serial"),
            ArgsError::MissingDir => write!(f, "missing app data directory"),
            ArgsError::MissingPorts => write!(f, "missing port"),
            ArgsError::InvalidPort(p) => write!(f, "invalid port {p:?}"),
        }
    }
}

pub const USAGE: &str = "usage: --guardian [--companion] <serial> <app-data-dir> <port>...";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Stopped,
    Released,
}

pub fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Args, ArgsError> {
    let mut args = args.into_iter().peekable();
    let companion = args.next_if(|a| a == COMPANION_FLAG).is_some();
    let serial = args.next().ok_or(ArgsError::MissingSerial)?;
    let dir = PathBuf::from(args.next().ok_or(ArgsError::MissingDir)?);
    let ports = args
        .map(|p| p.parse::<u16>().map_err(|_| ArgsError::InvalidPort(p)))
        .collect::<Result<Vec<_>, _>>()?;
    if ports.is_empty() {
        return Err(ArgsError::MissingPorts);
    }
    Ok(Args {
        serial,
        dir,
        ports,
        companion,
    })
}

pub fn spawn_args(args: &Args) -> Vec<String> {
    let mut out = Vec::new();
    if args.companion {
        out.push(COMPANION_FLAG.to_string());
    }
    out.push(args.serial.clone());
    out.push(args.dir.to_string_lossy().into_owned());
    out.extend(args.ports.iter().map(u16::to_string));
    out
}

pub fn run(reader: impl BufRead, runner: &dyn CommandRunner, args: &Args) -> Outcome {
    for line in reader.lines() {
        match line {
            Ok(line) if line.trim() == STOP_LINE => return Outcome::Stopped,
            Ok(_) => {}
            Err(_) => break,
        }
    }
    if args.companion {
        if let Err(e) = crate::companion_session::stop(runner, Some(&args.dir), &args.serial) {
            eprintln!("{e}");
        }
    }
    crate::proxy_restore::release_device_ports(runner, Some(&args.dir), &args.serial, &args.ports);
    Outcome::Released
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn args(companion: bool) -> Args {
        Args {
            serial: "emulator-5554".into(),
            dir: PathBuf::from("/nonexistent/beholder-guardian-test"),
            ports: vec![8080, 8081],
            companion,
        }
    }

    fn scripted(n: usize) -> bh_device::FakeRunner {
        let runner = bh_device::FakeRunner::new();
        for _ in 0..n {
            runner.enqueue_ok("");
        }
        runner
    }

    #[test]
    fn parses_serial_dir_and_every_port() {
        let parsed = parse_args(strings(&["emulator-5554", "/data", "8080", "8081"])).unwrap();
        assert_eq!(parsed.serial, "emulator-5554");
        assert_eq!(parsed.dir, PathBuf::from("/data"));
        assert_eq!(parsed.ports, vec![8080, 8081]);
        assert!(!parsed.companion);
    }

    #[test]
    fn parses_the_companion_flag() {
        let parsed = parse_args(strings(&["--companion", "R5", "/data", "8080"])).unwrap();
        assert!(parsed.companion);
        assert_eq!(parsed.serial, "R5");
    }

    #[test]
    fn rejects_missing_or_invalid_arguments() {
        assert_eq!(parse_args(strings(&[])), Err(ArgsError::MissingSerial));
        assert_eq!(parse_args(strings(&["R5"])), Err(ArgsError::MissingDir));
        assert_eq!(parse_args(strings(&["R5", "/d"])), Err(ArgsError::MissingPorts));
        assert_eq!(
            parse_args(strings(&["R5", "/d", "80x"])),
            Err(ArgsError::InvalidPort("80x".into()))
        );
        assert_eq!(
            parse_args(strings(&["R5", "/d", "8080", "70000"])),
            Err(ArgsError::InvalidPort("70000".into()))
        );
    }

    #[test]
    fn spawn_args_round_trip_through_parse() {
        for companion in [false, true] {
            let original = args(companion);
            assert_eq!(parse_args(spawn_args(&original)).unwrap(), original);
        }
    }

    #[test]
    fn a_stop_line_exits_without_touching_the_device() {
        let runner = scripted(8);
        let outcome = run(Cursor::new("stop\n"), &runner, &args(true));
        assert_eq!(outcome, Outcome::Stopped);
        assert!(runner.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn stop_is_trimmed() {
        let runner = scripted(8);
        assert_eq!(run(Cursor::new("  stop \r\n"), &runner, &args(false)), Outcome::Stopped);
        assert!(runner.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn eof_releases_the_proxy_and_every_port() {
        let runner = scripted(8);
        let outcome = run(Cursor::new(""), &runner, &args(false));
        assert_eq!(outcome, Outcome::Released);
        assert!(!runner.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn eof_on_a_phone_removes_each_tunnel() {
        let runner = scripted(8);
        let phone = Args {
            serial: "R5CT91".into(),
            ..args(false)
        };
        run(Cursor::new(""), &runner, &phone);
        let calls = runner.calls.lock().unwrap();
        assert!(calls.contains(&strings(&["-s", "R5CT91", "reverse", "--remove", "tcp:8080"])));
        assert!(calls.contains(&strings(&["-s", "R5CT91", "reverse", "--remove", "tcp:8081"])));
    }

    #[test]
    fn garbage_lines_are_ignored_and_eof_still_releases() {
        let plain = scripted(8);
        run(Cursor::new(""), &plain, &args(false));
        let noisy = scripted(8);
        let outcome = run(Cursor::new("hello\nSTOP\nstopping\n\n"), &noisy, &args(false));
        assert_eq!(outcome, Outcome::Released);
        assert_eq!(
            noisy.calls.lock().unwrap().len(),
            plain.calls.lock().unwrap().len()
        );
    }

    #[test]
    fn stop_after_other_lines_still_stops() {
        let runner = scripted(8);
        let outcome = run(Cursor::new("noise\nmore\nstop\n"), &runner, &args(false));
        assert_eq!(outcome, Outcome::Stopped);
        assert!(runner.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn a_companion_release_also_stops_the_companion() {
        let without = scripted(8);
        run(Cursor::new(""), &without, &args(false));
        let with = scripted(8);
        run(Cursor::new(""), &with, &args(true));
        assert!(with.calls.lock().unwrap().len() > without.calls.lock().unwrap().len());
    }

    struct Failing;
    impl std::io::Read for Failing {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("broken pipe"))
        }
    }

    #[test]
    fn a_read_error_counts_as_beholder_dying() {
        let runner = scripted(8);
        let outcome = run(std::io::BufReader::new(Failing), &runner, &args(false));
        assert_eq!(outcome, Outcome::Released);
        assert!(!runner.calls.lock().unwrap().is_empty());
    }
}
