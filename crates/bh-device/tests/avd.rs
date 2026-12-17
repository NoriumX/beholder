use bh_device::{
    enrich_avds_from_config, find_aapt, parse_avdmanager_list, parse_badging_package,
    parse_device_profiles, parse_sdkmanager_images_for,
};

const AVD_LIST: &str = "\
Available Android Virtual Devices:
    Name: Pixel_10_Pro_XL
  Device: pixel_10_pro_xl (Google)
    Path: /Users/x/.android/avd/Pixel_10_Pro_XL.avd
  Target: Google APIs PlayStore (Google Inc.)
          Based on: Android 17.0 (\"CinnamonBun\") Tag/ABI: google_apis_playstore/arm64-v8a
    Skin: pixel_10_pro_xl
  Sdcard: 512M
---------
    Name: Beholder_Test
  Device: pixel_7 (Google)
    Path: /Users/x/.android/avd/Beholder_Test.avd
  Target: Google APIs (based on Android 12L; API 32)
 Based on: Android 12L (Google APIs)
  Tag/ABI: google_apis/arm64-v8a
---------
";

const SDK_LIST: &str = "\
Installed packages:
  Path                                                            | Version | Description
  -------                                                         | ------- | -------
  build-tools;36.0.0                                              | 36.0.0  | Android SDK Build-Tools
  system-images;android-32;google_apis;arm64-v8a                  | 32.1.15 | Android 32 (Google APIs)
  system-images;android-36;google_apis;arm64-v8a                  | 36.1.23 | Android 36 (Google APIs)

Available Packages:
  Path                                                            | Version | Description
  -------                                                         | ------- | -------
  system-images;android-31;google_apis_playstore;arm64-v8a        | 31      | Android 31 (Google Play)
  system-images;android-37;google_apis;arm64-v8a                  | 37.1.4  | Android 37 (Google APIs)
  system-images;android-37;google_apis;x86_64                     | 37.1.4  | Android 37 (Google APIs)
  system-images;android-37;google_apis_playstore_ps16k;arm64-v8a  | 37.1.4  | Android 37 (Google Play ps16k)
  system-images;android-35;default;arm64-v8a                      | 35.1.1  | Android 35 (AOSP)
";

#[test]
fn parses_avds_with_readiness() {
    let avds = parse_avdmanager_list(AVD_LIST);
    assert_eq!(avds.len(), 2);
    assert_eq!(avds[0].name, "Pixel_10_Pro_XL");
    assert_eq!(avds[0].device.as_deref(), Some("pixel_10_pro_xl"));
    assert!(!avds[0].beholder_ready);
    assert_eq!(avds[0].image_tag.as_deref(), Some("google_apis_playstore"));
    assert_eq!(avds[1].name, "Beholder_Test");
    assert_eq!(avds[1].api_level, Some(32));
    assert!(avds[1].beholder_ready);
    assert_eq!(avds[1].image_tag.as_deref(), Some("google_apis"));
    assert_eq!(avds[1].abi.as_deref(), Some("arm64-v8a"));
}

#[test]
fn embedded_tag_abi_line_parses() {
    let avds = parse_avdmanager_list(AVD_LIST);
    assert!(avds[0]
        .image_tag
        .as_deref()
        .unwrap_or_default()
        .starts_with("google_apis_playstore"));
}

#[test]
fn google_apis_ps16k_is_rootable() {
    let stdout = "\
Name: Pixel_Ps16k
Device: pixel_10_pro_xl (Google)
Path: /Users/x/.android/avd/Pixel_Ps16k.avd
Target: Google APIs (Google Inc.)
 Based on: Android 17.0 Tag/ABI: google_apis_ps16k/arm64-v8a
---------
";
    let avds = parse_avdmanager_list(stdout);
    assert_eq!(avds.len(), 1);
    assert_eq!(avds[0].image_tag.as_deref(), Some("google_apis_ps16k"));
    assert!(avds[0].beholder_ready);
}

#[test]
fn enrich_overrides_from_config_ini() {
    let dir = std::env::temp_dir().join(format!("bh-avd-test-{}", std::process::id()));
    let avd_home = dir.join("MyAvd.avd");
    std::fs::create_dir_all(&avd_home).unwrap();
    std::fs::write(
        avd_home.join("config.ini"),
        "avd.ini.encoding=UTF-8\nhw.device.name=pixel_9_pro\nimage.sysdir.1=system-images/android-37.0/google_apis/arm64-v8a/\ntag.id=google_apis\n",
    )
    .unwrap();
    let stdout = format!(
        "Name: MyAvd\nDevice: old_device (Google)\nPath: {}\n Target: Whatever (Google Inc.)\n Based on: Android X Tag/ABI: google_apis_playstore/x86_64\n---------\n",
        avd_home.display()
    );
    let mut avds = parse_avdmanager_list(&stdout);
    assert_eq!(avds.len(), 1);
    assert!(!avds[0].beholder_ready);
    enrich_avds_from_config(&mut avds);
    assert_eq!(avds[0].api_level, Some(37));
    assert_eq!(avds[0].image_tag.as_deref(), Some("google_apis"));
    assert_eq!(avds[0].abi.as_deref(), Some("arm64-v8a"));
    assert!(avds[0].beholder_ready);
    assert_eq!(avds[0].device.as_deref(), Some("pixel_9_pro"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn sdkmanager_filters_rootable_arm64_and_sorts_desc() {
    let images = parse_sdkmanager_images_for(SDK_LIST, "aarch64");
    let pkgs: Vec<&str> = images.iter().map(|i| i.pkg.as_str()).collect();
    assert_eq!(
        pkgs,
        vec![
            "system-images;android-37;google_apis;arm64-v8a",
            "system-images;android-36;google_apis;arm64-v8a",
            "system-images;android-35;default;arm64-v8a",
            "system-images;android-32;google_apis;arm64-v8a",
        ]
    );
    assert!(images.iter().find(|i| i.api == 36).unwrap().installed);
    assert!(!images.iter().find(|i| i.api == 37).unwrap().installed);
}

const SDK_LIST_SLASH: &str = "\
Installed packages:
  build-tools/36.0.0                                                                      36.0.0                                      Android SDK Build-Tools 36
  system-images/android-35/google_apis/arm64-v8a                                          9.0.0                                       Google APIs ARM 64 v8a System Image
  system-images/android-37.0/google_apis_playstore/arm64-v8a                              6.0.0                                       Google Play ARM 64 v8a System Image
  system-images/android-37.2/google_apis_ps16k/arm64-v8a                                  6.0.0                                       16 KB Page Size Google APIs ARM 64 v8a System Image

Available packages:
  system-images/android-36/google_apis/arm64-v8a                                          8.0.0                                       Google APIs ARM 64 v8a System Image
  system-images/android-37.0/google_apis/arm64-v8a                                        7.0.0                                       Google APIs ARM 64 v8a System Image
  system-images/android-37.0/google_apis/x86_64                                           7.0.0                                       Google APIs Intel x86_64 Atom System Image
  system-images/android-34/default/arm64-v8a                                              5.0.0                                       ARM 64 v8a System Image
";

#[test]
fn sdkmanager_slash_format_normalizes_to_semicolon_pkgs() {
    let images = parse_sdkmanager_images_for(SDK_LIST_SLASH, "aarch64");
    let pkgs: Vec<&str> = images.iter().map(|i| i.pkg.as_str()).collect();
    assert_eq!(
        pkgs,
        vec![
            "system-images;android-37.0;google_apis;arm64-v8a",
            "system-images;android-37.2;google_apis_ps16k;arm64-v8a",
            "system-images;android-36;google_apis;arm64-v8a",
            "system-images;android-35;google_apis;arm64-v8a",
            "system-images;android-34;default;arm64-v8a",
        ]
    );
    assert_eq!(images.iter().find(|i| i.api == 37).unwrap().api, 37);
    assert!(images.iter().find(|i| i.api == 35).unwrap().installed);
    assert!(images
        .iter()
        .find(|i| i.tag == "google_apis_ps16k")
        .unwrap()
        .installed);
    assert!(!images.iter().find(|i| i.api == 36).unwrap().installed);
    assert!(!images.iter().any(|i| i.tag.contains("playstore")));
    assert!(!images.iter().any(|i| i.abi == "x86_64"));
}

#[test]
fn sdkmanager_mixed_formats_dedupe_by_normalized_pkg() {
    let mixed = "\
Installed packages:
  system-images;android-35;google_apis;arm64-v8a                  | 9.0.0 | Google APIs
Available packages:
  system-images/android-35/google_apis/arm64-v8a                                          9.0.0                                       Google APIs ARM 64 v8a System Image
  system-images/android-36/google_apis/arm64-v8a                                          8.0.0                                       Google APIs ARM 64 v8a System Image
";
    let images = parse_sdkmanager_images_for(mixed, "aarch64");
    assert_eq!(images.len(), 2);
    assert_eq!(images[0].pkg, "system-images;android-36;google_apis;arm64-v8a");
    assert_eq!(images[1].pkg, "system-images;android-35;google_apis;arm64-v8a");
    assert!(images[1].installed);
}

#[test]
fn device_profiles_filters_pixel_ids() {
    let out = "\
Available devices definitions:
id: 0 or \"ai_glasses_device\"
    Name: AI Glasses
    OEM : Google
---------
id: 1 or \"automotive_1024p_landscape\"
    Name: Automotive (1024p landscape)
---------
id: 27 or \"pixel_7\"
    Name: Pixel 7
    OEM : Google
---------
id: 31 or \"pixel_10_pro_xl\"
    Name: Pixel 10 Pro XL
---------
id: pixel_legacy || device
    Name: Legacy format
---------
";
    let ids = parse_device_profiles(out);
    assert_eq!(ids, vec!["pixel_7", "pixel_10_pro_xl", "pixel_legacy"]);
}

const BADGING: &str = "\
package: name='com.example.advisor' versionCode='12' versionName='1.2.3' platformBuildVersionName='14'
sdkVersion:'26'
targetSdkVersion:'34'
uses-permission: name='android.permission.INTERNET'
application-label:'Advisor'
";

#[test]
fn badging_package_line_extracts_name() {
    assert_eq!(
        parse_badging_package(BADGING),
        Some("com.example.advisor".to_string())
    );
}

#[test]
fn badging_without_package_line_returns_none() {
    let out = "sdkVersion:'26'\ntargetSdkVersion:'34'\napplication-label:'Advisor'\n";
    assert_eq!(parse_badging_package(out), None);
}

#[test]
fn badging_package_line_without_name_returns_none() {
    let out = "package: versionCode='12'\n";
    assert_eq!(parse_badging_package(out), None);
}

#[test]
fn find_aapt_prefers_highest_build_tools_version() {
    let dir = std::env::temp_dir().join(format!("bh-aapt-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for v in ["33.0.2", "34.0.0", "not-a-version"] {
        std::fs::create_dir_all(dir.join("build-tools").join(v)).unwrap();
        std::fs::write(dir.join("build-tools").join(v).join("aapt"), b"").unwrap();
    }
    assert_eq!(
        find_aapt(&dir),
        Some(dir.join("build-tools").join("34.0.0").join("aapt"))
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn find_aapt_returns_none_when_build_tools_missing() {
    let dir = std::env::temp_dir().join(format!("bh-aapt-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(find_aapt(&dir), None);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_copy_takes_the_next_free_name_and_leaves_runtime_files_behind() {
    let home = std::env::temp_dir().join(format!("bh-avd-copy-{}", std::process::id()));
    let avd = home.join("Lab.avd");
    std::fs::create_dir_all(avd.join("data/misc")).unwrap();
    std::fs::create_dir_all(avd.join("snapshots/beholder-emulator-5554")).unwrap();
    std::fs::write(home.join("Lab.ini"), "path=/x/avd/Lab.avd\npath.rel=avd/Lab.avd\ntarget=android-37.0\n").unwrap();
    std::fs::write(avd.join("config.ini"), "avd.name = <build>\n").unwrap();
    std::fs::write(avd.join("userdata-qemu.img.qcow2"), "disk").unwrap();
    std::fs::write(avd.join("data/misc/state"), "kept").unwrap();
    std::fs::write(avd.join("snapshots/beholder-emulator-5554/ram.bin"), "ram").unwrap();
    std::fs::write(avd.join("multiinstance.lock"), "").unwrap();
    std::fs::write(avd.join("hardware-qemu.ini"), "avd.name = Lab\n").unwrap();

    assert_eq!(bh_device::avd::duplicate_avd_in(&home, "Lab").unwrap(), "Lab_2");
    let copy = home.join("Lab_2.avd");
    assert_eq!(
        std::fs::read_to_string(home.join("Lab_2.ini")).unwrap(),
        "path=/x/avd/Lab_2.avd\npath.rel=avd/Lab_2.avd\ntarget=android-37.0\n"
    );
    assert_eq!(std::fs::read_to_string(copy.join("userdata-qemu.img.qcow2")).unwrap(), "disk");
    assert_eq!(std::fs::read_to_string(copy.join("data/misc/state")).unwrap(), "kept");
    assert!(copy.join("config.ini").exists());
    assert!(!copy.join("snapshots").exists());
    assert!(!copy.join("multiinstance.lock").exists());
    assert!(!copy.join("hardware-qemu.ini").exists());

    assert_eq!(bh_device::avd::duplicate_avd_in(&home, "Lab").unwrap(), "Lab_3");
    assert!(bh_device::avd::duplicate_avd_in(&home, "../Lab").is_err());
    assert!(bh_device::avd::duplicate_avd_in(&home, "Missing").is_err());
    assert!(!home.join("Missing_2.avd").exists());
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn creation_never_forces_an_overwrite() {
    let sdk = bh_device::FakeSdkRunner::new();
    sdk.enqueue_ok("");
    let manager = bh_device::AvdManager::new(&sdk);
    manager.create_avd("Lab_1", "image", "pixel_7").unwrap();
    let calls = sdk.calls.lock().unwrap();
    assert_eq!(calls[0].1, ["create", "avd", "-n", "Lab_1", "-k", "image", "-d", "pixel_7"]);
}

#[test]
fn invalid_names_never_reach_avdmanager() {
    let sdk = bh_device::FakeSdkRunner::new();
    let manager = bh_device::AvdManager::new(&sdk);
    for name in ["", "../Lab", ".hidden", "Lab/1", "-f", "My Lab"] {
        assert!(manager.create_avd(name, "image", "pixel_7").is_err());
    }
    assert!(sdk.calls.lock().unwrap().is_empty());
}

#[test]
fn local_image_discovery_does_not_request_the_remote_catalog() {
    let sdk = bh_device::FakeSdkRunner::new();
    sdk.enqueue_ok(SDK_LIST);
    sdk.enqueue_ok(SDK_LIST);
    let manager = bh_device::AvdManager::new(&sdk);
    manager.list_images(true).unwrap();
    manager.list_images(false).unwrap();
    let calls = sdk.calls.lock().unwrap();
    assert_eq!(calls[0].1, ["--list_installed"]);
    assert_eq!(calls[1].1, ["--list"]);
}
