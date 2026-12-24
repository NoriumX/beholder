pub const PROXY_HOST: &str = "10.0.2.2";
pub const DEVICE_PROXY_HOST: &str = "127.0.0.1";

pub fn proxy_host(serial: &str) -> &'static str {
    if bh_device::is_emulator_serial(serial) {
        PROXY_HOST
    } else {
        DEVICE_PROXY_HOST
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emulators_reach_the_host_through_the_alias_and_devices_through_the_tunnel() {
        assert_eq!(proxy_host("emulator-5554"), "10.0.2.2");
        assert_eq!(proxy_host("R5CT91"), "127.0.0.1");
    }
}
