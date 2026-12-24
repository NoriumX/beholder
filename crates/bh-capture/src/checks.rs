use bh_device::{CommandRunner, ProxyConfigurator};
use serde::Serialize;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize)]
pub struct CaptureCheck {
    pub id: String,
    pub title: String,
    pub status: CheckStatus,
    pub detail: String,
    pub fix: Option<String>,
}

fn check(id: &str, title: &str, status: CheckStatus, detail: String, fix: Option<String>) -> CaptureCheck {
    CaptureCheck {
        id: id.to_string(),
        title: title.to_string(),
        status,
        detail,
        fix,
    }
}

pub fn stopped_check() -> CaptureCheck {
    check(
        "capture",
        "Capture",
        CheckStatus::Ok,
        "capture stopped".into(),
        None,
    )
}

pub fn sink_check(alive: bool) -> CaptureCheck {
    if alive {
        check("sink", "Traffic sink", CheckStatus::Ok, "traffic sink is running".into(), None)
    } else {
        check(
            "sink",
            "Traffic sink",
            CheckStatus::Fail,
            "traffic sink is not running".into(),
            Some("Restart capture".into()),
        )
    }
}

pub async fn proxy_listener_check(port: u16) -> CaptureCheck {
    let connect = tokio::net::TcpStream::connect(("127.0.0.1", port));
    match tokio::time::timeout(std::time::Duration::from_millis(500), connect).await {
        Ok(Ok(_)) => check(
            "proxy",
            "Proxy listener",
            CheckStatus::Ok,
            format!("listening on 127.0.0.1:{port}"),
            None,
        ),
        _ => check(
            "proxy",
            "Proxy listener",
            CheckStatus::Fail,
            format!("nothing is listening on 127.0.0.1:{port}"),
            Some("Restart capture".into()),
        ),
    }
}

pub fn runner_failed_check(id: &str, title: &str, detail: String) -> CaptureCheck {
    check(id, title, CheckStatus::Fail, detail, None)
}

pub fn unknown_target_check() -> CaptureCheck {
    check(
        "device-proxy",
        "Device proxy",
        CheckStatus::Warn,
        "active target is unknown".into(),
        Some("Restart capture".into()),
    )
}

pub async fn companion_check(
    runner: Arc<dyn CommandRunner>,
    serial: String,
    port: u16,
) -> CaptureCheck {
    let read = tokio::task::spawn_blocking(move || {
        bh_device::companion::status(runner.as_ref(), &serial)
    })
    .await;
    let (status, detail) = match read {
        Ok(Ok(s)) if s.capture == "desktop" && s.port == port => {
            (CheckStatus::Ok, format!("capturing {}", s.package))
        }
        Ok(Ok(s)) => (
            CheckStatus::Fail,
            format!("companion is not capturing for this session ({}) {}", s.capture, s.error),
        ),
        Ok(Err(e)) => (CheckStatus::Fail, e.to_string()),
        Err(e) => (CheckStatus::Fail, e.to_string()),
    };
    let fix = (!matches!(status, CheckStatus::Ok)).then(|| "Restart capture".to_string());
    check("companion", "Companion app", status, detail, fix)
}

pub async fn device_tunnel_check(
    runner: Arc<dyn CommandRunner>,
    serial: String,
    port: u16,
    metro_port: u16,
) -> CaptureCheck {
    let read = tokio::task::spawn_blocking(move || {
        let device = bh_device::AdbDevice::new(runner.as_ref(), &serial);
        let proxy = device.has_reverse(port)?;
        let metro = device.has_reverse(metro_port)?;
        Ok::<_, bh_device::DeviceError>((proxy, metro))
    })
    .await;
    let (status, detail) = match read {
        Ok(Ok((true, true))) => (
            CheckStatus::Ok,
            format!("adb reverse tcp:{port} and tcp:{metro_port} are active"),
        ),
        Ok(Ok((true, false))) => (
            CheckStatus::Fail,
            format!("adb reverse tcp:{metro_port} is missing"),
        ),
        Ok(Ok((false, _))) => (CheckStatus::Fail, format!("adb reverse tcp:{port} is missing")),
        Ok(Err(e)) => (CheckStatus::Fail, e.to_string()),
        Err(e) => (CheckStatus::Fail, e.to_string()),
    };
    let fix = (!matches!(status, CheckStatus::Ok)).then(|| "Restart capture".to_string());
    check("device-tunnel", "Device tunnel", status, detail, fix)
}

pub async fn device_proxy_check(
    runner: Arc<dyn CommandRunner>,
    serial: String,
    port: u16,
) -> CaptureCheck {
    let expected = format!("{}:{}", crate::hosts::proxy_host(&serial), port);
    let read = tokio::task::spawn_blocking(move || {
        let device = bh_device::AdbDevice::new(runner.as_ref(), &serial);
        ProxyConfigurator::current_proxy(&device)
    })
    .await;
    match read {
        Ok(Ok(Some(actual))) if actual == expected => check(
            "device-proxy",
            "Device proxy",
            CheckStatus::Ok,
            format!("device routes through {actual}"),
            None,
        ),
        Ok(Ok(Some(actual))) => check(
            "device-proxy",
            "Device proxy",
            CheckStatus::Fail,
            format!("device proxy points to {actual}, expected {expected}"),
            Some("Restart capture".into()),
        ),
        Ok(Ok(None)) => check(
            "device-proxy",
            "Device proxy",
            CheckStatus::Fail,
            "device has no http_proxy set".into(),
            Some("Restart capture".into()),
        ),
        Ok(Err(e)) => check(
            "device-proxy",
            "Device proxy",
            CheckStatus::Fail,
            e.to_string(),
            Some("Restart capture".into()),
        ),
        Err(e) => check(
            "device-proxy",
            "Device proxy",
            CheckStatus::Fail,
            e.to_string(),
            None,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dead_sink_asks_for_a_restart() {
        let down = sink_check(false);
        assert!(matches!(down.status, CheckStatus::Fail));
        assert_eq!(down.fix.as_deref(), Some("Restart capture"));
        let up = sink_check(true);
        assert!(matches!(up.status, CheckStatus::Ok));
        assert!(up.fix.is_none());
    }

    #[tokio::test]
    async fn the_listener_check_tells_open_from_closed_ports() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(matches!(proxy_listener_check(port).await.status, CheckStatus::Ok));
        drop(listener);
        let closed = proxy_listener_check(port).await;
        assert!(matches!(closed.status, CheckStatus::Fail));
        assert_eq!(closed.fix.as_deref(), Some("Restart capture"));
    }

    fn reverse_list(ports: &[u16]) -> Arc<bh_device::FakeRunner> {
        let runner = Arc::new(bh_device::FakeRunner::new());
        for _ in 0..2 {
            let listing: String = ports
                .iter()
                .map(|p| format!("host-19 tcp:{p} tcp:{p}\n"))
                .collect();
            runner.enqueue_ok(&listing);
        }
        runner
    }

    #[tokio::test]
    async fn the_tunnel_check_fails_when_the_metro_reverse_is_missing() {
        let both = device_tunnel_check(reverse_list(&[8080, 8081]), "R5CT91".into(), 8080, 8081).await;
        assert!(matches!(both.status, CheckStatus::Ok));
        let only_proxy = device_tunnel_check(reverse_list(&[8080]), "R5CT91".into(), 8080, 8081).await;
        assert!(matches!(only_proxy.status, CheckStatus::Fail));
        assert!(only_proxy.detail.contains("8081"), "{}", only_proxy.detail);
        let none = device_tunnel_check(reverse_list(&[]), "R5CT91".into(), 8080, 8081).await;
        assert!(none.detail.contains("8080"), "{}", none.detail);
    }

    #[test]
    fn an_unknown_target_warns() {
        assert!(matches!(unknown_target_check().status, CheckStatus::Warn));
    }
}
