//! Readiness checks.
//!
//! `hematite doctor` answers one question honestly: can this machine run a
//! transfer right now, and if not, what is missing? Every check reports what it
//! observed rather than what it assumes, so a failing check can be acted on.

use serde::Serialize;
use std::fmt;
use std::path::{Path, PathBuf};

/// Outcome of a single readiness check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// The requirement is satisfied.
    Pass,
    /// The app can run, but a feature will be degraded.
    Warn,
    /// The app cannot do its job until this is fixed.
    Fail,
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pass => "ok",
            Self::Warn => "warn",
            Self::Fail => "fail",
        })
    }
}

/// One named requirement and what was observed.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    /// Short machine-stable name, for example `adb`.
    pub name: &'static str,
    /// What was observed.
    pub status: Status,
    /// Human-readable explanation, including the remedy when one exists.
    pub detail: String,
}

impl Check {
    fn new(name: &'static str, status: Status, detail: impl Into<String>) -> Self {
        Self {
            name,
            status,
            detail: detail.into(),
        }
    }
}

/// The complete readiness picture for this machine.
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    /// Product version that produced the report.
    pub version: &'static str,
    /// Whether every hard requirement passed.
    pub ok: bool,
    /// Individual checks, in the order a user should read them.
    pub checks: Vec<Check>,
}

impl Report {
    /// Whether any check failed.
    #[must_use]
    pub fn failed(&self) -> bool {
        self.checks.iter().any(|c| c.status == Status::Fail)
    }
}

/// Run every readiness check.
#[must_use]
pub fn run() -> Report {
    let checks = vec![
        platform_check(),
        adb_check(),
        webview_check(),
        data_dir_check(),
    ];
    let ok = !checks.iter().any(|c| c.status == Status::Fail);
    Report {
        version: crate::VERSION,
        ok,
        checks,
    }
}

fn platform_check() -> Check {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    if os == "windows" {
        Check::new("platform", Status::Pass, format!("Windows on {arch}"))
    } else {
        Check::new(
            "platform",
            Status::Warn,
            format!("{os} on {arch}: supported for development, Windows is the shipping target"),
        )
    }
}

fn adb_check() -> Check {
    match find_on_path("adb.exe").or_else(|| find_on_path("adb")) {
        Some(path) => Check::new("adb", Status::Pass, format!("found {}", path.display())),
        None => Check::new(
            "adb",
            Status::Warn,
            "Android's device bridge (adb) was not found. It ships with the app installer; \
             for development install Android Platform Tools.",
        ),
    }
}

fn webview_check() -> Check {
    if !cfg!(windows) {
        return Check::new("webview2", Status::Warn, "not applicable on this platform");
    }
    let candidates = [
        Path::new(r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application"),
        Path::new(r"C:\Program Files\Microsoft\EdgeWebView\Application"),
    ];
    if candidates.iter().any(|p| p.exists()) {
        Check::new("webview2", Status::Pass, "WebView2 runtime present")
    } else {
        Check::new(
            "webview2",
            Status::Warn,
            "WebView2 runtime not found. It is preinstalled on current Windows and \
             otherwise installed by the app setup.",
        )
    }
}

fn data_dir_check() -> Check {
    let Some(dir) = data_dir() else {
        return Check::new(
            "data-dir",
            Status::Fail,
            "cannot determine a per-user data directory",
        );
    };
    if let Err(err) = std::fs::create_dir_all(&dir) {
        return Check::new(
            "data-dir",
            Status::Fail,
            format!("cannot create {}: {err}", dir.display()),
        );
    }
    let probe = dir.join(".write-probe");
    match std::fs::write(&probe, b"ok").and_then(|()| std::fs::remove_file(&probe)) {
        Ok(()) => Check::new("data-dir", Status::Pass, dir.display().to_string()),
        Err(err) => Check::new(
            "data-dir",
            Status::Fail,
            format!("cannot write to {}: {err}", dir.display()),
        ),
    }
}

/// The per-user directory Hematite owns for caches, journals and logs.
#[must_use]
pub fn data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("Hematite"))
}

fn find_on_path(binary: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(binary))
        .find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_is_consistent_with_its_checks() {
        let report = run();
        assert_eq!(report.ok, !report.failed());
        assert!(!report.checks.is_empty());
    }

    #[test]
    fn every_check_has_a_detail_and_stable_name() {
        for check in run().checks {
            assert!(!check.name.is_empty());
            assert!(!check.detail.trim().is_empty());
        }
    }

    #[test]
    fn status_serializes_lowercase() {
        let json = serde_json::to_string(&Status::Warn).unwrap();
        assert_eq!(json, "\"warn\"");
    }

    #[test]
    fn data_dir_is_user_scoped() {
        let dir = data_dir().expect("a home directory exists in tests");
        assert!(
            dir.ends_with("Hematite"),
            "unexpected data dir: {}",
            dir.display()
        );
    }
}
