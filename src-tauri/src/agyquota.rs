//! The signed-in Antigravity account's own headless quota command.
//! agy before 1.1.11 could submit slash commands as model prompts.
use crate::usage::{UsageDetail, UsageReport, UsageWindow};
use chrono::DateTime;
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    process::{Output, Stdio},
    time::Duration,
};

fn executable() -> Option<PathBuf> {
    let name = if cfg!(windows) { "agy.exe" } else { "agy" };
    let mut dirs: Vec<_> = std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths)
                .filter(|p| p.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    // Desktop launchers may not inherit the shell's PATH.
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local/bin"));
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("agy/bin"));
    }
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

async fn run(path: &Path, args: &[&str], timeout: Duration) -> Result<Output, String> {
    let mut cmd = crate::platform::background_command(path);
    cmd.args(args)
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    let mut cmd = tokio::process::Command::from(cmd);
    cmd.kill_on_drop(true);
    let child = cmd
        .spawn()
        .map_err(|_| "Could not start agy. Check your Antigravity CLI installation.".to_string())?;
    tokio::time::timeout(timeout, child.wait_with_output())
        .await
        .map_err(|_| {
            "agy timed out while checking quota. Retry when Antigravity is online.".to_string()
        })?
        .map_err(|_| "Could not start agy. Check your Antigravity CLI installation.".into())
}

#[tauri::command]
pub async fn fetch_agy_quota() -> Result<UsageReport, String> {
    let path = executable().ok_or("Install and sign in to the Antigravity CLI (agy) to see live quota. Desktop activity is available in Local.")?;
    let version = run(&path, &["--version"], Duration::from_secs(5)).await?;
    let version_text = String::from_utf8_lossy(&version.stdout);
    if !version.status.success() || !supported_version(&version_text) {
        return Err("Update agy to 1.1.11 or later to read headless quota.".into());
    }
    let output = run(
        &path,
        &[
            "--settings",
            r#"{"disableSlashCommands":false}"#,
            "--disable-slash-commands=false",
            "--print",
            "/usage",
            "--output-format",
            "json",
            "--print-timeout",
            "15s",
        ],
        Duration::from_secs(20),
    )
    .await?;
    if !output.status.success() {
        return Err(
            "agy could not read subscription quota. Check /usage in the signed-in Antigravity CLI."
                .into(),
        );
    }
    parse(&output.stdout)
}

fn supported_version(text: &str) -> bool {
    semver::Version::parse(text.trim().trim_start_matches('v'))
        .is_ok_and(|v| v >= semver::Version::new(1, 1, 11))
}

#[derive(Deserialize)]
struct Response {
    status: String,
    command: Command,
}
#[derive(Deserialize)]
struct Command {
    name: String,
    data: Groups,
}
#[derive(Deserialize)]
struct Groups {
    groups: Vec<Group>,
}
#[derive(Deserialize)]
struct Group {
    name: String,
    buckets: Vec<Bucket>,
}
#[derive(Deserialize)]
struct Bucket {
    name: String,
    window: Option<String>,
    remaining_fraction: Option<f64>,
    remaining_amount: Option<f64>,
    reset_time: Option<String>,
    #[serde(default)]
    disabled: bool,
}

fn parse(bytes: &[u8]) -> Result<UsageReport, String> {
    let response: Response = serde_json::from_slice(bytes)
        .map_err(|_| "Unrecognized agy quota response. Check /usage in your Antigravity CLI.")?;
    if response.status != "SUCCESS" || response.command.name != "usage" {
        return Err("Antigravity quota is unavailable for the signed-in agy account.".into());
    }
    let mut windows = vec![];
    let mut details = vec![];
    for group in response.command.data.groups {
        for b in group.buckets {
            if b.disabled {
                continue;
            }
            let (period, window_minutes) = match b.window.as_deref() {
                Some("5h") => ("5-Hour", Some(300)),
                Some("weekly") => ("Weekly", Some(10080)),
                _ => (b.name.as_str(), None),
            };
            let title = format!("{} · {period}", group.name);
            if let Some(remaining) = b.remaining_fraction.filter(|f| (0.0..=1.0).contains(f)) {
                windows.push(UsageWindow {
                    title,
                    remaining,
                    utilization: 1.0 - remaining,
                    window_minutes,
                    resets_at: b
                        .reset_time
                        .filter(|s| DateTime::parse_from_rfc3339(s).is_ok()),
                    trailing: None,
                    eta_secs: None,
                    machine_share: None,
                    others_share: None,
                    share_confidence: None,
                    window_budget: None,
                });
            } else if let Some(amount) = b.remaining_amount.filter(|v| v.is_finite() && *v >= 0.0) {
                details.push(UsageDetail {
                    label: title,
                    value: format!("{amount} remaining"),
                });
            }
        }
    }
    if windows.is_empty() && details.is_empty() {
        return Err("agy reported no active quota buckets for this account.".into());
    }
    Ok(UsageReport {
        windows,
        details,
        source_label: "Antigravity quota · agy".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn older_or_unrecognized_versions_cannot_run_slash_prompts() {
        assert!(!supported_version("1.1.10"));
        assert!(!supported_version("1.1.11-rc.1"));
        assert!(!supported_version("unknown"));
        assert!(supported_version("v1.1.11\n"));
        assert!(supported_version("1.5.21"));
    }

    #[test]
    fn reads_grouped_windows_and_balances_without_inventing_percentages() {
        let data = json!({"status":"SUCCESS","command":{"name":"usage","data":{"groups":[
            {"name":"Gemini Models","buckets":[
                {"name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":0.75,"reset_time":"2024-03-01T00:00:00Z"},
                {"name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0},
                {"name":"Unused","remaining_fraction":1.0,"disabled":true},
                {"name":"Missing fraction"},
                {"name":"Malformed fraction","remaining_fraction":75}]},
            {"name":"Credits","buckets":[{"name":"Balance","remaining_amount":15}]}
        ]}}});
        let report = parse(&serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(report.windows.len(), 2);
        assert_eq!(report.windows[0].title, "Gemini Models · 5-Hour");
        assert_eq!(report.windows[0].utilization, 0.25);
        assert_eq!(report.windows[0].window_minutes, Some(300));
        assert_eq!(
            report.windows[0].resets_at.as_deref(),
            Some("2024-03-01T00:00:00Z")
        );
        assert_eq!(report.windows[1].utilization, 1.0);
        assert_eq!(report.details[0].value, "15 remaining");
        assert!(
            parse(br#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[]}}}"#)
                .is_err()
        );
        assert!(parse(br#"{"status":"ERROR"}"#).is_err());
    }

    #[tokio::test]
    #[ignore = "requires an installed agy and a signed-in Antigravity subscription"]
    async fn installed_agy_returns_quota() {
        let report = fetch_agy_quota().await.unwrap();
        assert!(!report.windows.is_empty() || !report.details.is_empty());
    }
}
