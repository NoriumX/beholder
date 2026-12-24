use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const FLAG: &str = "--lab-profile";

pub(crate) fn start(
    avd: &str,
    port: u16,
    instance: &str,
    gpu: Option<&str>,
) -> Result<Child, String> {
    let mut cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd.args([
        FLAG,
        avd,
        &port.to_string(),
        instance,
        gpu.unwrap_or_default(),
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .spawn()
    .map_err(|e| format!("Could not supervise {avd}: {e}"))
}

pub fn run(args: impl Iterator<Item = String>) -> Result<(), String> {
    let [avd, port, instance, gpu]: [String; 4] = args
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| "Missing Lab profile arguments")?;
    let port = port.parse::<u16>().map_err(|_| "Invalid emulator port")?;
    if !(5554..=5682).contains(&port)
        || port % 2 != 0
        || avd.is_empty()
        || avd.len() > 100
        || avd.starts_with('-')
        || !avd
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        || instance.len() != 36
        || !instance.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
        || !matches!(gpu.as_str(), "" | "auto" | "host" | "software")
    {
        return Err("Invalid Lab profile arguments".into());
    }
    let sdk = bh_device::RealSdkRunner::discover().map_err(|e| e.to_string())?;
    let gpu = (!gpu.is_empty()).then_some(gpu.as_str());
    let child = bh_device::avd::launch_temporary_emulator(&sdk, &avd, port, &instance, gpu)
        .map_err(|e| e.to_string())?;
    supervise(child, std::io::stdin())
}

fn supervise(mut child: Child, mut owner: impl Read + Send + 'static) -> Result<(), String> {
    let (done, stopped) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = owner.read(&mut [0]);
        let _ = done.send(());
    });
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Err(format!("Temporary emulator exited unexpectedly ({status})"));
        }
        if stopped.recv_timeout(Duration::from_millis(100)) != Err(mpsc::RecvTimeoutError::Timeout)
        {
            break;
        }
    }
    #[cfg(unix)]
    {
        let sent = Command::new("/bin/kill")
            .args(["-TERM", &child.id().to_string()])
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        let start = Instant::now();
        while sent && start.elapsed() < Duration::from_secs(25) {
            if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    child
        .kill()
        .and_then(|_| child.wait())
        .map_err(|e| format!("Could not close temporary emulator: {e}"))?;
    if cfg!(unix) {
        return Err("Temporary emulator required a forced shutdown".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_launches_before_sdk_discovery() {
        let id = bh_routes::share::new_uuid();
        for args in [
            ["../other", "5554", &id, "host"],
            ["Demo", "5555", &id, "host"],
            ["Demo", "5037", &id, "host"],
            ["Demo", "5554", "unknown", "host"],
            ["Demo", "5554", &id, "-wipe-data"],
        ] {
            assert_eq!(
                run(args.map(str::to_owned).into_iter()).unwrap_err(),
                "Invalid Lab profile arguments"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn owner_disconnect_reaps_only_the_assigned_child() {
        use std::os::unix::net::UnixStream;
        let start = || {
            let (owner, pipe) = UnixStream::pair().unwrap();
            let child = Command::new("sleep").arg("20").spawn().unwrap();
            (owner, std::thread::spawn(move || supervise(child, pipe)))
        };
        let (first, a) = start();
        let (second, b) = start();
        drop(first);
        a.join().unwrap().unwrap();
        assert!(!b.is_finished());
        drop(second);
        b.join().unwrap().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn early_emulator_exit_is_not_reported_as_cleanup() {
        use std::os::unix::net::UnixStream;
        let (_owner, pipe) = UnixStream::pair().unwrap();
        let child = Command::new("true").spawn().unwrap();
        assert!(supervise(child, pipe)
            .unwrap_err()
            .contains("exited unexpectedly"));
    }
}
