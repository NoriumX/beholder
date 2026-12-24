pub mod agent;
pub mod apks;
pub mod canvas;
pub mod capture;
pub mod checkout;
pub mod config;
pub mod console;
pub mod controls;
pub mod crawl;
pub mod db;
pub mod devices;
pub mod doctor;
pub mod export;
pub mod host_rules;
pub mod lab;
pub mod lab_history;
pub mod mocks;
pub mod restore;
pub mod routes;
pub mod share;
pub mod uitree;

pub(crate) fn emu_avd_name(runner: &std::sync::Arc<bh_device::RealRunner>, serial: &str) -> Option<String> {
    avd_name(runner.as_ref(), serial)
}

pub(crate) fn avd_name(runner: &dyn bh_device::CommandRunner, serial: &str) -> Option<String> {
    let out = runner.run(&["-s", serial, "emu", "avd", "name"]).ok()?;
    out.stdout
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && *l != "OK")
        .map(|s| s.to_string())
}

pub(crate) async fn device_names(runner: &std::sync::Arc<bh_device::RealRunner>, serial: &str) -> Vec<String> {
    let mut names = vec![serial.to_string()];
    if bh_device::is_emulator_serial(serial) {
        let (runner, serial) = (runner.clone(), serial.to_string());
        names.extend(tokio::task::spawn_blocking(move || emu_avd_name(&runner, &serial)).await.ok().flatten());
    }
    names
}

pub(crate) fn port_alive(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        std::time::Duration::from_millis(300),
    )
    .is_ok()
}
