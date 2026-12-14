//! End-to-end checks on the shipped binary.

use assert_cmd::Command;

fn hematite() -> Command {
    Command::cargo_bin("hematite").expect("binary builds")
}

#[test]
fn version_is_reported() {
    let out = hematite().arg("version").output().expect("runs");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("hematite"), "unexpected output: {stdout}");
}

#[test]
fn version_json_has_expected_keys() {
    let out = hematite()
        .args(["version", "--json"])
        .output()
        .expect("runs");
    assert!(out.status.success());
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(value["name"], "hematite");
    assert!(value["version"].as_str().is_some_and(|v| !v.is_empty()));
}

#[test]
fn doctor_json_is_machine_readable() {
    let out = hematite()
        .args(["doctor", "--json"])
        .output()
        .expect("runs");
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    let checks = value["checks"].as_array().expect("checks array");
    assert!(checks.len() >= 4);
    assert!(value["ok"].is_boolean());
    for check in checks {
        assert!(check["name"].is_string());
        assert!(check["detail"].is_string());
    }
}

#[test]
fn doctor_exit_code_matches_report() {
    let out = hematite()
        .args(["doctor", "--json"])
        .output()
        .expect("runs");
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("valid json");
    let ok = value["ok"].as_bool().expect("ok boolean");
    assert_eq!(out.status.success(), ok, "exit code disagrees with report");
}
