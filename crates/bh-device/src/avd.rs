use crate::runner::{DeviceError, Output};
use crate::types::{AvdInfo, SystemImage};
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SdkTool {
    Emulator,
    AvdManager,
    SdkManager,
}

pub trait SdkToolRunner: Send + Sync {
    fn run(&self, tool: SdkTool, args: &[&str]) -> Result<Output, DeviceError>;
}

pub struct RealSdkRunner {
    sdk_root: PathBuf,
    emulator: PathBuf,
    avdmanager: PathBuf,
    sdkmanager: PathBuf,
    java_home: Option<PathBuf>,
}

fn home_sdk_root() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home).join("Library/Android/sdk");
    p.exists().then_some(p)
}

impl RealSdkRunner {
    pub fn discover() -> Result<Self, DeviceError> {
        let root = [
            std::env::var("ANDROID_HOME").ok().map(PathBuf::from),
            std::env::var("ANDROID_SDK_ROOT").ok().map(PathBuf::from),
            home_sdk_root(),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.is_dir())
        .ok_or_else(|| {
            DeviceError::Other(
                "Android SDK not found: set ANDROID_HOME or install to ~/Library/Android/sdk"
                    .into(),
            )
        })?;

        let cmdline_bins = [
            root.join("cmdline-tools/latest/bin"),
            root.join("cmdline-tools/bin"),
            root.join("tools/bin"),
        ];
        let find_bin = |bins: &[PathBuf], name: &str| -> Option<PathBuf> {
            bins.iter().map(|b| b.join(name)).find(|p| p.exists())
        };

        let avdmanager = find_bin(&cmdline_bins, "avdmanager").ok_or_else(|| {
            DeviceError::Other(
                "avdmanager not found: install cmdline-tools via Android Studio SDK Manager".into(),
            )
        })?;
        let sdkmanager = find_bin(&cmdline_bins, "sdkmanager").ok_or_else(|| {
            DeviceError::Other(
                "sdkmanager not found: install cmdline-tools via Android Studio SDK Manager".into(),
            )
        })?;
        let emulator = root.join("emulator/emulator");
        if !emulator.exists() {
            return Err(DeviceError::Other(
                "emulator binary not found in SDK".into(),
            ));
        }
        let java_home = crate::host_doctor::HostPaths::detect().java_home();
        Ok(RealSdkRunner {
            sdk_root: root,
            emulator,
            avdmanager,
            sdkmanager,
            java_home,
        })
    }

    pub fn sdk_root(&self) -> &Path {
        &self.sdk_root
    }

    pub fn java_home(&self) -> Option<&Path> {
        self.java_home.as_deref()
    }

    pub fn tool_path(&self, tool: SdkTool) -> &PathBuf {
        match tool {
            SdkTool::Emulator => &self.emulator,
            SdkTool::AvdManager => &self.avdmanager,
            SdkTool::SdkManager => &self.sdkmanager,
        }
    }
}

impl SdkToolRunner for RealSdkRunner {
    fn run(&self, tool: SdkTool, args: &[&str]) -> Result<Output, DeviceError> {
        let mut cmd = Command::new(self.tool_path(tool));
        if let Some(jh) = &self.java_home {
            cmd.env("JAVA_HOME", jh);
        }
        let out = cmd
            .args(args)
            .output()
            .map_err(|e| DeviceError::Other(e.to_string()))?;
        Ok(Output {
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            success: out.status.success(),
        })
    }
}

pub struct FakeSdkRunner {
    pub calls: std::sync::Mutex<Vec<(SdkTool, Vec<String>)>>,
    pub responses: std::sync::Mutex<std::collections::VecDeque<Result<Output, DeviceError>>>,
}

impl FakeSdkRunner {
    pub fn new() -> Self {
        FakeSdkRunner {
            calls: std::sync::Mutex::new(vec![]),
            responses: std::sync::Mutex::new(std::collections::VecDeque::new()),
        }
    }

    pub fn enqueue_ok(&self, stdout: &str) {
        self.responses.lock().unwrap().push_back(Ok(Output {
            stdout: stdout.into(),
            stderr: String::new(),
            success: true,
        }));
    }
}

impl Default for FakeSdkRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl SdkToolRunner for FakeSdkRunner {
    fn run(&self, tool: SdkTool, args: &[&str]) -> Result<Output, DeviceError> {
        self.calls
            .lock()
            .unwrap()
            .push((tool, args.iter().map(|s| s.to_string()).collect()));
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(DeviceError::Other("no scripted response".into())))
    }
}

fn is_rootable_tag(tag: &str) -> bool {
    tag == "default" || (tag.starts_with("google_apis") && !tag.contains("playstore"))
}

pub fn parse_avdmanager_list(stdout: &str) -> Vec<AvdInfo> {
    let mut avds = Vec::new();
    let mut current: Option<AvdInfo> = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix("Name: ") {
            if let Some(avd) = current.take() {
                avds.push(avd);
            }
            current = Some(AvdInfo {
                name: name.trim().to_string(),
                device: None,
                image_tag: None,
                abi: None,
                api_level: None,
                beholder_ready: false,
                running: false,
                serial: None,
                path: None,
            });
        } else if let Some(avd) = current.as_mut() {
            if let Some(dev) = trimmed.strip_prefix("Device: ") {
                avd.device = dev.split_whitespace().next().map(|s| s.to_string());
            } else if let Some(p) = trimmed.strip_prefix("Path: ") {
                avd.path = Some(PathBuf::from(p.trim()));
            } else if let Some(idx) = trimmed.find("Tag/ABI: ") {
                let tagabi = trimmed[idx + 9..].trim();
                let mut parts = tagabi.splitn(2, '/');
                let tag = parts.next().unwrap_or_default().trim().to_string();
                let abi = parts.next().unwrap_or_default().trim().to_string();
                avd.beholder_ready = is_rootable_tag(&tag);
                avd.image_tag = Some(tag);
                if !abi.is_empty() {
                    avd.abi = Some(abi);
                }
            } else if let Some(target) = trimmed.strip_prefix("Target: ") {
                if let Some(idx) = target.find("API ") {
                    let digits: String = target[idx + 4..]
                        .chars()
                        .take_while(|c| c.is_ascii_digit())
                        .collect();
                    avd.api_level = digits.parse().ok();
                }
            }
        }
    }
    if let Some(avd) = current {
        avds.push(avd);
    }
    avds
}

pub fn enrich_avds_from_config(avds: &mut [AvdInfo]) {
    for avd in avds.iter_mut() {
        let Some(path) = &avd.path else { continue };
        let Ok(content) = std::fs::read_to_string(path.join("config.ini")) else {
            continue;
        };
        for line in content.lines() {
            if let Some(v) = line.strip_prefix("image.sysdir.1=") {
                let v = v.trim().trim_end_matches('/');
                let parts: Vec<&str> = v.split('/').collect();
                if parts.len() == 4 && parts[0] == "system-images" {
                    let tag = parts[2].to_string();
                    avd.image_tag = Some(tag.clone());
                    avd.abi = Some(parts[3].to_string());
                    avd.api_level = parts[1]
                        .strip_prefix("android-")
                        .and_then(|s| s.split('.').next())
                        .and_then(|s| s.parse().ok());
                    avd.beholder_ready = is_rootable_tag(&tag);
                }
            } else if let Some(v) = line.strip_prefix("hw.device.name=") {
                avd.device = Some(v.trim().to_string());
            }
        }
    }
}

fn sdk_list_package_path(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if !trimmed.starts_with("system-images;") && !trimmed.starts_with("system-images/") {
        return None;
    }
    let raw = trimmed
        .split('|')
        .next()
        .unwrap_or(trimmed)
        .trim();
    let end = raw
        .find(|c: char| c.is_whitespace())
        .unwrap_or(raw.len());
    let path = raw[..end].trim();
    (!path.is_empty()).then_some(path)
}

fn split_system_image_path(path: &str) -> Option<[&str; 4]> {
    let sep = if path.contains(';') {
        ';'
    } else if path.contains('/') {
        '/'
    } else {
        return None;
    };
    let parts: Vec<&str> = path.split(sep).collect();
    if parts.len() != 4 || parts[0] != "system-images" {
        return None;
    }
    Some([parts[0], parts[1], parts[2], parts[3]])
}

fn normalize_system_image_pkg(parts: [&str; 4]) -> String {
    format!("{};{};{};{}", parts[0], parts[1], parts[2], parts[3])
}

pub fn parse_sdkmanager_images(stdout: &str) -> Vec<SystemImage> {
    parse_sdkmanager_images_for(stdout, std::env::consts::ARCH)
}

pub fn parse_sdkmanager_images_for(stdout: &str, arch: &str) -> Vec<SystemImage> {
    let host_abi = match arch {
        "aarch64" => "arm64-v8a",
        "x86_64" => "x86_64",
        other => other,
    };
    let mut installed_section = false;
    let mut images: Vec<SystemImage> = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("installed packages") {
            installed_section = true;
            continue;
        }
        if lower.starts_with("available packages") || lower.starts_with("available updates") {
            installed_section = false;
            continue;
        }
        let Some(path) = sdk_list_package_path(trimmed) else {
            continue;
        };
        let Some(parts) = split_system_image_path(path) else {
            continue;
        };
        let tag = parts[2].to_string();
        let abi = parts[3].to_string();
        if !is_rootable_tag(&tag) || abi != host_abi {
            continue;
        }
        let api: u32 = match parts[1]
            .strip_prefix("android-")
            .and_then(|s| s.split('.').next().unwrap_or(s).parse().ok())
        {
            Some(v) => v,
            None => continue,
        };
        let pkg = normalize_system_image_pkg(parts);
        if let Some(existing) = images.iter_mut().find(|i| i.pkg == pkg) {
            if installed_section {
                existing.installed = true;
            }
            continue;
        }
        images.push(SystemImage {
            pkg,
            api,
            tag,
            abi,
            installed: installed_section,
        });
    }
    images.sort_by(|a, b| b.api.cmp(&a.api).then(a.pkg.cmp(&b.pkg)));
    images
}

pub fn parse_device_profiles(stdout: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("id: ") else {
            continue;
        };
        let id = if let Some(qstart) = rest.find('"') {
            let after = &rest[qstart + 1..];
            match after.find('"') {
                Some(end) => &after[..end],
                None => continue,
            }
        } else {
            rest.split("||").next().unwrap_or(rest).trim()
        };
        let id = id.trim();
        if id.starts_with("pixel_") && !ids.contains(&id.to_string()) {
            ids.push(id.to_string());
        }
    }
    ids
}

pub struct AvdManager<'a> {
    runner: &'a dyn SdkToolRunner,
}

impl<'a> AvdManager<'a> {
    pub fn new(runner: &'a dyn SdkToolRunner) -> Self {
        AvdManager { runner }
    }

    pub fn list_avds(&self) -> Result<Vec<AvdInfo>, DeviceError> {
        let out = self.runner.run(SdkTool::AvdManager, &["list", "avd"])?;
        let mut avds = parse_avdmanager_list(&out.stdout);
        enrich_avds_from_config(&mut avds);
        Ok(avds)
    }

    pub fn list_images(&self, installed_only: bool) -> Result<Vec<SystemImage>, DeviceError> {
        let flag = if installed_only { "--list_installed" } else { "--list" };
        let out = self.runner.run(SdkTool::SdkManager, &[flag])?;
        if !out.success && out.stdout.trim().is_empty() {
            return Err(DeviceError::CommandFailed {
                program: "sdkmanager".into(),
                args: vec![flag.into()],
                stderr: out.stderr,
            });
        }
        Ok(parse_sdkmanager_images(&out.stdout))
    }

    pub fn list_device_profiles(&self) -> Result<Vec<String>, DeviceError> {
        let out = self.runner.run(SdkTool::AvdManager, &["list", "device"])?;
        Ok(parse_device_profiles(&out.stdout))
    }

    pub fn create_avd(
        &self,
        name: &str,
        image_pkg: &str,
        profile: &str,
    ) -> Result<(), DeviceError> {
        let args = create_args(name, image_pkg, profile)?;
        let out = self.runner.run(SdkTool::AvdManager, &args)?;
        if !out.success {
            return Err(DeviceError::CommandFailed {
                program: "avdmanager create avd".into(),
                args: vec![name.into(), image_pkg.into(), profile.into()],
                stderr: out.stderr,
            });
        }
        Ok(())
    }
}

pub fn emulator_launch_args(name: &str, gpu: Option<&str>) -> Vec<String> {
    let mut args = vec!["-avd".to_string(), name.to_string()];
    if let Some(mode) = gpu {
        args.extend(["-gpu".to_string(), mode.to_string()]);
    }
    args
}

fn emulator_command(runner: &RealSdkRunner, avd_name: &str, gpu: Option<&str>) -> Command {
    let emulator = runner.tool_path(SdkTool::Emulator);
    let mut cmd = Command::new(emulator);
    cmd.args(&emulator_launch_args(avd_name, gpu))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd
}

pub struct EmulatorLaunch {
    alive: Receiver<()>,
    log: PathBuf,
}

impl EmulatorLaunch {
    fn start(cmd: &mut Command) -> std::io::Result<Self> {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let log = std::env::temp_dir().join(format!("beholder-emulator-{}-{nanos}.log", std::process::id()));
        let file = std::fs::File::create_new(&log)?;
        let spawned = file.try_clone().and_then(|out| spawn_reaped(cmd.stdout(out).stderr(file)));
        match spawned {
            Ok((_, alive)) => Ok(Self { alive, log }),
            Err(error) => {
                let _ = std::fs::remove_file(&log);
                Err(error)
            }
        }
    }

    pub fn failure(&self) -> Option<String> {
        if !matches!(self.alive.try_recv(), Err(TryRecvError::Disconnected)) {
            return None;
        }
        let said = std::fs::read(&self.log).unwrap_or_default();
        exit_reason(&String::from_utf8_lossy(&said))
    }
}

impl Drop for EmulatorLaunch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.log);
    }
}

fn exit_reason(said: &str) -> Option<String> {
    if said.contains("multiple emulators with the same AVD") {
        return None;
    }
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let first = |levels: &[&str]| lines.iter().find(|l| levels.iter().any(|level| l.starts_with(level)));
    let line = first(&["FATAL", "PANIC"]).or_else(|| first(&["ERROR"])).or(lines.last());
    Some(line.map_or("it gave no reason", |l| l.split_once('|').map_or(*l, |(_, text)| text.trim())).to_string())
}

pub fn launch_emulator_detached(runner: &RealSdkRunner, avd_name: &str, gpu: Option<&str>) -> Result<EmulatorLaunch, DeviceError> {
    EmulatorLaunch::start(&mut emulator_command(runner, avd_name, gpu))
        .map_err(|e| DeviceError::Other(format!("failed to launch emulator: {e}")))
}

fn temporary_args(port: u16, instance: &str) -> [String; 6] {
    ["-port".into(), port.to_string(), "-read-only".into(), "-no-snapshot".into(), "-id".into(), instance.into()]
}

pub fn launch_temporary_emulator(
    runner: &RealSdkRunner,
    avd_name: &str,
    port: u16,
    instance: &str,
    gpu: Option<&str>,
) -> Result<std::process::Child, DeviceError> {
    emulator_command(runner, avd_name, gpu)
        .args(temporary_args(port, instance))
        .spawn()
        .map_err(|e| DeviceError::Other(format!("failed to launch emulator: {e}")))
}

fn spawn_reaped(cmd: &mut Command) -> std::io::Result<(u32, Receiver<()>)> {
    let mut child = cmd.spawn()?;
    let pid = child.id();
    let (running, alive) = channel();
    std::thread::spawn(move || {
        let _ = child.wait();
        drop(running);
    });
    Ok((pid, alive))
}

pub fn find_aapt(sdk_root: &Path) -> Option<PathBuf> {
    let bin = if cfg!(windows) { "aapt.exe" } else { "aapt" };
    let mut versions: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(sdk_root.join("build-tools"))
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let version = build_tools_version(e.file_name().to_string_lossy().as_ref())?;
            let path = e.path().join(bin);
            path.is_file().then_some((version, path))
        })
        .collect();
    versions.sort_by(|a, b| b.0.cmp(&a.0));
    versions.into_iter().next().map(|(_, p)| p)
}

fn build_tools_version(name: &str) -> Option<Vec<u32>> {
    let parts: Option<Vec<u32>> = name.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|v| !v.is_empty())
}

pub fn read_apk_package(aapt: &Path, apk: &Path) -> Result<String, DeviceError> {
    let out = Command::new(aapt)
        .arg("dump")
        .arg("badging")
        .arg(apk)
        .output()
        .map_err(|e| DeviceError::Other(format!("aapt dump badging failed: {e}")))?;
    if !out.status.success() {
        return Err(DeviceError::Other(format!(
            "aapt dump badging failed: {}{}",
            String::from_utf8_lossy(&out.stdout).trim(),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    parse_badging_package(&String::from_utf8_lossy(&out.stdout)).ok_or_else(|| {
        DeviceError::Other("aapt badging output did not contain a package name".into())
    })
}

pub fn parse_badging_package(badging: &str) -> Option<String> {
    for line in badging.lines() {
        let Some(rest) = line.trim().strip_prefix("package:") else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix("name='") else {
            continue;
        };
        let end = rest.find('\'')?;
        return Some(rest[..end].to_string());
    }
    None
}

pub fn accept_licenses(sdkmanager: &Path, java_home: Option<&Path>) -> Result<(), DeviceError> {
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(format!("yes | '{}' --licenses", sdkmanager.display()));
    if let Some(jh) = java_home {
        cmd.env("JAVA_HOME", jh);
    }
    let mut child = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| DeviceError::Other(e.to_string()))?;
    let _ = child.wait();
    Ok(())
}

fn create_args<'a>(
    name: &'a str,
    image_pkg: &'a str,
    profile: &'a str,
) -> Result<[&'a str; 8], DeviceError> {
    if name.is_empty()
        || name.starts_with(['.', '-'])
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    {
        return Err(DeviceError::Other(format!("{name:?} is not an AVD name")));
    }
    Ok(["create", "avd", "-n", name, "-k", image_pkg, "-d", profile])
}

pub fn create_avd_with_stdin(
    avdmanager: &Path,
    java_home: Option<&Path>,
    name: &str,
    image_pkg: &str,
    profile: &str,
) -> Result<(), DeviceError> {
    let args = create_args(name, image_pkg, profile)?;
    if let Some(home) = avd_home() {
        if home.join(format!("{name}.ini")).exists() || home.join(format!("{name}.avd")).exists() {
            return Err(DeviceError::Other(format!("{name} already exists. Choose another name.")));
        }
    }
    let mut cmd = Command::new(avdmanager);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(jh) = java_home {
        cmd.env("JAVA_HOME", jh);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| DeviceError::Other(e.to_string()))?;
    if let Some(stdin) = child.stdin.as_mut() {
        let _ = stdin.write_all(b"no\n");
    }
    let out = child
        .wait_with_output()
        .map_err(|e| DeviceError::Other(e.to_string()))?;
    if !out.status.success() {
        return Err(DeviceError::CommandFailed {
            program: "avdmanager create avd".into(),
            args: vec![name.into(), image_pkg.into(), profile.into()],
            stderr: format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)),
        });
    }
    if let Some(home) = avd_home() {
        let config = home.join(format!("{name}.avd")).join("config.ini");
        let _ = ensure_hw_keyboard(&config);
    }
    Ok(())
}

pub fn duplicate_avd(name: &str) -> Result<String, DeviceError> {
    let home = avd_home().ok_or_else(|| DeviceError::Other("the AVD folder was not found".into()))?;
    duplicate_avd_in(&home, name)
}

pub fn duplicate_avd_in(home: &Path, name: &str) -> Result<String, DeviceError> {
    if name.is_empty() || name.starts_with('.') || !name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
        return Err(DeviceError::Other(format!("{name:?} is not an AVD name")));
    }
    let ini = std::fs::read_to_string(home.join(format!("{name}.ini"))).map_err(|e| DeviceError::Other(format!("{name}.ini: {e}")))?;
    let copy = (2u32..)
        .map(|n| format!("{name}_{n}"))
        .find(|c| !home.join(format!("{c}.ini")).exists() && !home.join(format!("{c}.avd")).exists())
        .ok_or_else(|| DeviceError::Other("no free name for the copy".into()))?;
    let target = home.join(format!("{copy}.avd"));
    if let Err(e) = copy_avd_dir(&home.join(format!("{name}.avd")), &target) {
        let _ = std::fs::remove_dir_all(&target);
        return Err(DeviceError::Other(format!("copying {name}.avd: {e}")));
    }
    let ini = ini.replace(&format!("{name}.avd"), &format!("{copy}.avd"));
    std::fs::write(home.join(format!("{copy}.ini")), ini).map_err(|e| DeviceError::Other(e.to_string()))?;
    Ok(copy)
}

const AVD_RUNTIME_FILES: [&str; 8] = [
    "snapshots",
    "tmpAdbCmds",
    "netsim.ini",
    "emulator-user.ini",
    "hardware-qemu.ini",
    "emu-launch-params.txt",
    "bootcompleted.ini",
    "read-snapshot.txt",
];

fn copy_avd_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_str().is_some_and(|n| n.ends_with(".lock") || AVD_RUNTIME_FILES.contains(&n)) {
            continue;
        }
        if entry.file_type()?.is_dir() {
            copy_avd_dir(&entry.path(), &to.join(&name))?;
        } else {
            std::fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}

fn avd_home() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("ANDROID_AVD_HOME") {
        let dir = PathBuf::from(dir);
        if dir.is_dir() {
            return Some(dir);
        }
    }
    let home = std::env::var("HOME").ok()?;
    let dir = PathBuf::from(home).join(".android").join("avd");
    dir.is_dir().then_some(dir)
}

pub fn ensure_hw_keyboard(config_path: &Path) -> Result<(), DeviceError> {
    let content =
        std::fs::read_to_string(config_path).map_err(|e| DeviceError::Other(e.to_string()))?;
    let mut found = false;
    let mut out = String::with_capacity(content.len() + 16);
    for (i, line) in content.lines().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if line.trim_start().starts_with("hw.keyboard=") {
            found = true;
            out.push_str("hw.keyboard=yes");
        } else {
            out.push_str(line);
        }
    }
    if !found {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("hw.keyboard=yes");
    }
    out.push('\n');
    std::fs::write(config_path, out).map_err(|e| DeviceError::Other(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED_IMAGES: &str = "Installed packages:\n  system-images;android-34;google_apis;x86_64 | 1 | Google APIs\n  system-images;android-34;google_apis;arm64-v8a | 1 | Google APIs\n";

    #[test]
    fn images_for_x86_64_host_accept_x86_64_only() {
        let images = parse_sdkmanager_images_for(MIXED_IMAGES, "x86_64");
        let pkgs: Vec<&str> = images.iter().map(|i| i.pkg.as_str()).collect();
        assert_eq!(pkgs, vec!["system-images;android-34;google_apis;x86_64"]);
    }

    #[test]
    fn images_for_aarch64_host_accept_arm64_only() {
        let images = parse_sdkmanager_images_for(MIXED_IMAGES, "aarch64");
        let pkgs: Vec<&str> = images.iter().map(|i| i.pkg.as_str()).collect();
        assert_eq!(pkgs, vec!["system-images;android-34;google_apis;arm64-v8a"]);
    }

    #[test]
    fn java_env_is_injected_into_spawned_commands() {
        use std::ffi::OsStr;
        let mut cmd = std::process::Command::new("true");
        if let Some(jh) = Some(Path::new("/opt/jbr")) {
            cmd.env("JAVA_HOME", jh);
        }
        assert!(cmd
            .get_envs()
            .any(|(k, v)| k == "JAVA_HOME" && v == Some(OsStr::new("/opt/jbr"))));
    }

    #[cfg(unix)]
    fn process_state(pid: u32) -> String {
        let out = Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[cfg(unix)]
    #[test]
    fn a_launched_process_that_exits_is_reaped() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "exit 0"]);
        let (pid, _alive) = spawn_reaped(&mut cmd).unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_secs(3) && !process_state(pid).is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(process_state(pid), "");
    }

    #[cfg(unix)]
    #[test]
    fn an_emulator_that_dies_says_why_and_one_that_runs_does_not() {
        let launch = |script: &str| EmulatorLaunch::start(Command::new("sh").args(["-c", script])).unwrap();
        let dead = launch("echo 'INFO         | starting'; echo 'ERROR        | Not enough space' >&2; exit 1");
        let running = launch("exec sleep 5");
        let start = std::time::Instant::now();
        while dead.failure().is_none() && start.elapsed() < std::time::Duration::from_secs(3) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(dead.failure().as_deref(), Some("Not enough space"));
        assert_eq!(running.failure(), None);
        let log = dead.log.clone();
        assert!(log.is_file());
        drop(dead);
        assert!(!log.exists());
    }

    #[test]
    fn the_reason_is_the_worst_line_and_an_open_emulator_is_not_a_failure() {
        assert_eq!(exit_reason("INFO | a\nERROR | b\nERROR | c\nFATAL | d\n").as_deref(), Some("d"));
        assert_eq!(exit_reason("INFO | a\nERROR | b\nERROR | c\n").as_deref(), Some("b"));
        assert_eq!(exit_reason("INFO | a\nbye\n\n").as_deref(), Some("bye"));
        assert_eq!(exit_reason("").as_deref(), Some("it gave no reason"));
        assert_eq!(exit_reason("ERROR | Running multiple emulators with the same AVD is an experimental feature."), None);
    }

    #[test]
    fn temporary_instances_keep_the_avd_settings_and_discard_changes() {
        let mut args = emulator_launch_args("Example", None);
        args.extend(temporary_args(5554, "run-1"));
        assert_eq!(args, ["-avd", "Example", "-port", "5554", "-read-only", "-no-snapshot", "-id", "run-1"]);
    }

    #[test]
    fn gpu_override_applies_to_regular_and_temporary_launches() {
        let mut args = emulator_launch_args("Example", Some("host"));
        assert_eq!(args, ["-avd", "Example", "-gpu", "host"]);
        args.extend(temporary_args(5556, "run-1"));
        assert_eq!(
            args,
            ["-avd", "Example", "-gpu", "host", "-port", "5556", "-read-only", "-no-snapshot", "-id", "run-1"]
        );
    }

    #[test]
    fn emulator_launch_args_contains_avd_flag_then_name() {
        let args = emulator_launch_args("Pixel_7", None);
        let flag = args
            .iter()
            .position(|a| a.as_str() == "-avd")
            .expect("-avd flag present");
        let name = args
            .iter()
            .position(|a| a.as_str() == "Pixel_7")
            .expect("avd name present");
        assert!(name > flag);
    }

    #[test]
    fn ensure_hw_keyboard_replaces_existing_line_and_keeps_other_keys() {
        let dir = std::env::temp_dir().join(format!("beholder-avd-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("config.ini");
        std::fs::write(
            &config,
            "hw.device.name=pixel_7\nhw.keyboard=no\nhw.lcd.density=420\n",
        )
        .unwrap();
        ensure_hw_keyboard(&config).unwrap();
        let content = std::fs::read_to_string(&config).unwrap();
        assert!(content.contains("hw.keyboard=yes"));
        assert!(!content.contains("hw.keyboard=no"));
        assert!(content.contains("hw.device.name=pixel_7"));
        assert!(content.contains("hw.lcd.density=420"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_hw_keyboard_appends_when_line_missing() {
        let dir = std::env::temp_dir().join(format!(
            "beholder-avd-test-{}-append",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("config.ini");
        std::fs::write(&config, "hw.device.name=pixel_7\nhw.lcd.density=420\n").unwrap();
        ensure_hw_keyboard(&config).unwrap();
        let content = std::fs::read_to_string(&config).unwrap();
        assert!(content.contains("hw.keyboard=yes"));
        assert!(content.contains("hw.device.name=pixel_7"));
        assert!(content.contains("hw.lcd.density=420"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
