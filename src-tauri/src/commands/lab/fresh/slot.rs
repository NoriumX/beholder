use crate::sessions::Sessions;
use std::net::TcpListener;

pub(super) struct Slot<'a>(pub u16, &'a Sessions);

impl<'a> Slot<'a> {
    pub(super) fn reserve(
        sessions: &'a Sessions,
        avd: &str,
        devices: &[bh_device::Device],
    ) -> Result<Self, String> {
        Self::claim(sessions, avd, |port| {
            !devices
                .iter()
                .any(|d| d.serial == format!("emulator-{port}"))
                && (port..=port + 1).all(|p| TcpListener::bind(("127.0.0.1", p)).is_ok())
        })
    }

    fn claim(
        sessions: &'a Sessions,
        avd: &str,
        free: impl Fn(u16) -> bool,
    ) -> Result<Self, String> {
        let mut active = sessions.profiles.lock().unwrap_or_else(|e| e.into_inner());
        if active
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(avd))
        {
            return Err(format!("Lab is already using {avd}"));
        }
        let port = (5554..=5584)
            .step_by(2)
            .find(|p| !active.iter().any(|(_, used)| used == p) && free(*p))
            .ok_or("No free emulator port")?;
        active.push((avd.to_owned(), port));
        Ok(Self(port, sessions))
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.1
            .profiles
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(_, port)| *port != self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reserves_profiles_and_port_pairs_until_each_owner_exits() {
        let sessions = Sessions::default();
        let slots: Vec<_> = (0..4)
            .map(|i| Slot::claim(&sessions, &format!("Case{i}"), |p| p > 5554).unwrap())
            .collect();
        assert_eq!(
            slots.iter().map(|s| s.0).collect::<Vec<_>>(),
            [5556, 5558, 5560, 5562]
        );
        assert!(Slot::claim(&sessions, "case0", |_| true).is_err());
        assert!(Slot::claim(&sessions, "extra", |p| p == 5556).is_err());
        let mut slots = slots;
        assert!(sessions.lab_in_use().await);
        assert!(sessions.serves("emulator-5558").await);
        drop(slots.remove(1));
        assert!(!sessions.serves("emulator-5558").await);
        assert!(sessions.serves("emulator-5560").await);
        assert_eq!(
            Slot::claim(&sessions, "Case1", |p| p > 5554).unwrap().0,
            5558
        );
        assert!(Slot::claim(&sessions, "Case2", |_| true).is_err());
        drop(slots);
        assert!(!sessions.lab_in_use().await);
    }
}
