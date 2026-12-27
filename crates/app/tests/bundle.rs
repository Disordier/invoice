//! What the installers are made of: `tauri.conf.json` is read by the bundler
//! only when a package is built, so a mistake would show up at a release.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

fn config() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_bundle_is_on_with_the_agreed_targets() {
    let config = config();
    assert_eq!(config["bundle"]["active"], json!(true));
    let targets: BTreeSet<&str> = config["bundle"]["targets"]
        .as_array()
        .expect("targets is a list")
        .iter()
        .map(|target| target.as_str().unwrap())
        .collect();
    // No AppImage: it would carry a copy of the system libraries, which the
    // notices say are not distributed.
    assert_eq!(targets, BTreeSet::from(["nsis", "dmg", "app", "deb"]));
}

#[test]
fn name_and_identifier_do_not_change() {
    let config = config();
    assert_eq!(config["productName"], json!("Fatture"));
    assert_eq!(config["identifier"], json!("io.github.disordier.invoice"));
}

#[test]
fn the_version_has_one_source() {
    // Without the key Tauri takes the version of the Cargo package.
    assert_eq!(config().get("version"), None);
}

#[test]
fn the_licences_travel_with_the_package() {
    let config = config();
    let resources = config["bundle"]["resources"]
        .as_object()
        .expect("resources maps sources to targets");
    for name in ["LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY-NOTICES.md"] {
        let source = format!("../../{name}");
        assert_eq!(resources.get(&source), Some(&json!(name)), "{source}");
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(&source);
        assert!(file.is_file(), "{source} does not exist");
    }
}

#[test]
fn the_package_says_what_it_is() {
    let bundle = &config()["bundle"];
    assert_eq!(bundle["publisher"], json!("Disordier"));
    assert_eq!(
        bundle["shortDescription"],
        json!("Visualizzatore di fatture elettroniche FatturaPA")
    );
    assert_eq!(bundle["category"], json!("Finance"));
    let copyright = bundle["copyright"].as_str().unwrap_or_default();
    assert!(copyright.contains("MIT OR Apache-2.0"), "{copyright}");
}

#[test]
fn windows_installs_for_the_user() {
    let windows = &config()["bundle"]["windows"];
    assert_eq!(windows["nsis"]["installMode"], json!("currentUser"));
    assert_eq!(windows["nsis"]["languages"], json!(["Italian"]));
    assert_eq!(
        windows["webviewInstallMode"]["type"],
        json!("downloadBootstrapper")
    );
}

#[test]
fn macos_is_signed_ad_hoc_without_a_certificate() {
    let macos = &config()["bundle"]["macOS"];
    assert_eq!(macos["signingIdentity"], json!("-"));
    assert_eq!(macos["minimumSystemVersion"], json!("11.0"));
}

#[test]
fn no_updater_is_configured() {
    let config = config();
    assert_eq!(config["plugins"].get("updater"), None);
    let artifacts = &config["bundle"]["createUpdaterArtifacts"];
    assert!(
        artifacts.is_null() || artifacts == &json!(false),
        "{artifacts}"
    );
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let manifest = fs::read_to_string(manifest).unwrap();
    assert!(
        !manifest
            .lines()
            .any(|line| !line.starts_with('#') && line.contains("tauri-plugin-updater")),
        "the app depends on the updater"
    );
}

#[test]
fn the_notices_name_what_the_bundler_adds() {
    // tauri-cli puts its GStreamer plugin in every .deb, and has no setting to
    // leave it out: what is in it has to be told like the rest.
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../THIRD-PARTY-NOTICES.md");
    let notices = fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let (_, rest) = notices
        .split_once("\n## Plugin GStreamer di Tauri")
        .expect("the notices have no section for the plugin");
    let section = rest.split("\n## ").next().unwrap();
    for told in [
        "libgsttauriasset.so",
        "gst-plugin-tauri 0.0.2",
        "https://github.com/tauri-apps/tauri-gstreamer-plugin",
        "Copyright (c) 2017 - Present Tauri Apps Contributors",
        "**gstreamer 0.25.4** (",
        "**gstreamer-base 0.25.4** (",
        "**percent-encoding ",
    ] {
        assert!(section.contains(told), "{told} is not in the section");
    }
}
