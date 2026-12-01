//! Per-model token usage from Claude Code's local session transcripts
//! (`~/.claude/projects/**/*.jsonl`). Port of the Swift `LocalStatsDataSource`.
//!
//! Each assistant message carries `message.model` and a `message.usage`
//! breakdown (input / cache_creation / cache_read / output). We aggregate every
//! model id seen within the time window and price each via the bundled table.

use crate::pricing::{ModelCost, Pricing};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const ASSISTANT_MARKER: &str = "\"type\":\"assistant\"";

#[derive(Serialize, Clone)]
pub struct ModelCostDTO {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_create: f64,
    pub total: f64,
}

#[derive(Serialize, Clone)]
pub struct ModelUsageDTO {
    pub id: String,
    pub display_name: String,
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_create: i64,
    /// Tokens reported by a tool without a component breakdown. Normally zero,
    /// but keeping the bucket prevents a provider's authoritative total from
    /// disappearing merely because an older client omitted the split.
    pub unattributed: i64,
    pub total: i64,
    /// Largest single bucket; breakdown bars fill proportionally to this.
    pub max_component: i64,
    pub cost: Option<ModelCostDTO>,
}

/// Per-model Claude Code token usage over the last `window_secs`, from
/// `~/.claude/projects`. Returns an empty vec when there's nothing; this is the
/// Claude Code [`crate::tools::ToolAdapter`] implementation's data source.
/// Synchronous (file IO) — call via `spawn_blocking`.
pub fn collect(window_secs: i64) -> Vec<ModelUsageDTO> {
    let now = Utc::now().timestamp();
    collect_range(now - window_secs, now)
}

/// Per-model Claude Code token usage for messages with `start <= timestamp <
/// end` (unix seconds). The device-share fit uses this to price the span a
/// provider window covered *as of* an observation, which need not end now.
pub fn collect_range(start: i64, end: i64) -> Vec<ModelUsageDTO> {
    collect_range_for_account(start, end, None).unwrap_or_default()
}

pub fn collect_range_for_account(
    start: i64,
    end: i64,
    account: Option<&str>,
) -> Option<Vec<ModelUsageDTO>> {
    let attribution = account.map(|_| crate::account::attribution_snapshot());
    let projects = crate::credentials::claude_config_dir()
        .map(|d| d.join("projects"))
        .unwrap_or_default();

    let files = session_files(&projects);
    let mut totals: HashMap<String, Totals> = HashMap::new();

    let pricing = Pricing::loaded();
    for event in collect_events(&files) {
        if event.ts < start || event.ts >= end {
            continue;
        }
        if let (Some(key), Some(snapshot)) = (account, &attribution) {
            if !event.model.starts_with("claude") {
                continue;
            }
            let identity = snapshot.attribution("claude", event.ts);
            if identity.status != "exact" {
                return None;
            }
            if identity.account_key != key {
                continue;
            }
        }
        totals.entry(event.model.clone()).or_default().add_priced(
            event.usage,
            &event.model,
            &pricing,
            event.ts,
        );
    }

    let mut models: Vec<ModelUsageDTO> = totals
        .into_iter()
        .map(|(id, t)| {
            let cache_create = t.cache_create_5m + t.cache_create_1h;
            let cost = t.cost().map(|c| ModelCostDTO {
                input: c.input,
                output: c.output,
                cache_read: c.cache_read,
                cache_create: c.cache_create,
                total: c.total(),
            });
            let total = t.input + t.output + t.cache_read + cache_create;
            let max_component = t.input.max(t.output).max(t.cache_read).max(cache_create);
            ModelUsageDTO {
                display_name: display_name(&id),
                id,
                input: t.input,
                output: t.output,
                cache_read: t.cache_read,
                cache_create,
                unattributed: 0,
                total,
                max_component,
                cost,
            }
        })
        .collect();

    models.sort_by(|a, b| b.total.cmp(&a.total));
    Some(models)
}

/// One project's pooled token + $ usage over the window — "which repo ate my
/// tokens", for the Local tab's project breakdown.
#[derive(Serialize, Clone)]
pub struct ProjectUsageDTO {
    pub project: String,
    pub tokens: i64,
    pub cost: f64,
}

/// Per-project Claude Code usage over the last `window_secs`, grouped by the
/// session's working directory (`cwd`), priced per-model. Sorted desc by tokens.
/// Synchronous (file IO) — call via `spawn_blocking`.
pub fn collect_by_project(window_secs: i64) -> Vec<ProjectUsageDTO> {
    let dir = crate::credentials::claude_config_dir()
        .map(|d| d.join("projects"))
        .unwrap_or_default();
    let files = session_files(&dir);
    let now = Utc::now().timestamp();
    // project -> (model -> token totals) so each model prices at its own rate.
    let mut acc: HashMap<String, HashMap<String, Totals>> = HashMap::new();

    let pricing = Pricing::loaded();
    for event in collect_events(&files) {
        let age = now - event.ts;
        if age < 0 || age >= window_secs {
            continue;
        }
        acc.entry(event.project)
            .or_default()
            .entry(event.model.clone())
            .or_default()
            .add_priced(event.usage, &event.model, &pricing, event.ts);
    }

    let mut out: Vec<ProjectUsageDTO> = acc
        .into_iter()
        .map(|(project, models)| {
            let mut tokens = 0i64;
            let mut cost = 0f64;
            for (_, t) in models {
                let cache_create = t.cache_create_5m + t.cache_create_1h;
                tokens += t.input + t.output + t.cache_read + cache_create;
                if let Some(c) = t.cost() {
                    cost += c.total();
                }
            }
            ProjectUsageDTO {
                project,
                tokens,
                cost,
            }
        })
        .collect();
    out.sort_by(|a, b| b.tokens.cmp(&a.tokens));
    out
}

#[derive(Default, Clone, Copy)]
struct Totals {
    priced: ModelCost,
    unpriced: bool,
    input: i64,
    output: i64,
    cache_read: i64,
    cache_create_5m: i64,
    cache_create_1h: i64,
}

impl Totals {
    fn cost(&self) -> Option<ModelCost> {
        if self.unpriced {
            None
        } else {
            Some(self.priced)
        }
    }

    fn add_priced(&mut self, other: Totals, model: &str, pricing: &Pricing, at: i64) {
        self.add_totals(other);
        match pricing.cost_request(
            model,
            [
                other.input,
                other.output,
                other.cache_read,
                other.cache_create_5m,
                other.cache_create_1h,
            ],
            at,
        ) {
            Some(c) => self.priced.add(c),
            None => self.unpriced = true,
        }
    }

    fn add(&mut self, u: Option<&Usage>) {
        let Some(u) = u else { return };
        self.input += u.input_tokens.unwrap_or(0);
        self.output += u.output_tokens.unwrap_or(0);
        self.cache_read += u.cache_read_input_tokens.unwrap_or(0);
        let cc5 = u
            .cache_creation
            .as_ref()
            .and_then(|c| c.ephemeral_5m_input_tokens)
            .unwrap_or(0);
        let cc1 = u
            .cache_creation
            .as_ref()
            .and_then(|c| c.ephemeral_1h_input_tokens)
            .unwrap_or(0);
        let cct = u.cache_creation_input_tokens.unwrap_or(0);
        // Older rows may omit the breakdown but populate the total; default
        // those to the cheaper 5m bucket.
        if cc5 + cc1 == 0 && cct > 0 {
            self.cache_create_5m += cct;
        } else {
            self.cache_create_5m += cc5;
            self.cache_create_1h += cc1;
        }
    }

    fn add_totals(&mut self, other: Totals) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_create_5m += other.cache_create_5m;
        self.cache_create_1h += other.cache_create_1h;
    }
}

#[derive(Deserialize)]
struct Row {
    r#type: Option<String>,
    timestamp: Option<String>,
    /// Working directory the session ran in, e.g. "/Users/me/projects/app".
    /// Present on assistant rows; its final component is the project name.
    cwd: Option<String>,
    /// Fallback event key for rare rows whose nested API message lacks an id.
    uuid: Option<String>,
    message: Option<Message>,
}

#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<i64>,
    cache_creation_input_tokens: Option<i64>,
    cache_read_input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    cache_creation: Option<CacheCreation>,
}

#[derive(Deserialize)]
struct CacheCreation {
    ephemeral_5m_input_tokens: Option<i64>,
    ephemeral_1h_input_tokens: Option<i64>,
}

#[derive(Clone)]
struct ClaudeEvent {
    ts: i64,
    project: String,
    model: String,
    usage: Totals,
}

/// Claude Code writes multiple assistant rows for one API message while the
/// response is progressing. Every row repeats (and occasionally updates) the
/// same cumulative `message.usage`; summing the rows double-counts it. Keep the
/// final row per message id within each transcript.
fn collect_events(files: &[PathBuf]) -> Vec<ClaudeEvent> {
    let mut out = Vec::new();
    for file in files {
        let fallback = encoded_dir_name(file);
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        out.extend(parse_events(&text, &fallback));
    }
    out
}

fn parse_events(text: &str, fallback_project: &str) -> Vec<ClaudeEvent> {
    let mut final_by_message: HashMap<String, ClaudeEvent> = HashMap::new();
    for (line_no, line) in text.lines().enumerate() {
        if !line.contains(ASSISTANT_MARKER) {
            continue;
        }
        let Ok(row) = serde_json::from_str::<Row>(line) else {
            continue;
        };
        if row.r#type.as_deref() != Some("assistant") {
            continue;
        }
        let Some(ts) = row.timestamp.as_deref().and_then(parse_ts) else {
            continue;
        };
        let project = row
            .cwd
            .as_deref()
            .map(project_name)
            .unwrap_or_else(|| fallback_project.to_string());
        let Some(msg) = row.message else { continue };
        let Some(model) = msg.model else { continue };
        if model.starts_with('<') || msg.usage.is_none() {
            continue;
        }
        let key = msg
            .id
            .or(row.uuid)
            .unwrap_or_else(|| format!("anonymous-{line_no}"));
        let mut usage = Totals::default();
        usage.add(msg.usage.as_ref());
        final_by_message.insert(
            key,
            ClaudeEvent {
                ts,
                project,
                model,
                usage,
            },
        );
    }
    final_by_message.into_values().collect()
}

/// Recursively collect every `*.jsonl` under `dir`.
fn session_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_jsonl(dir, &mut out);
    out
}

fn collect_jsonl(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            out.push(path);
        }
    }
}

fn parse_ts(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.timestamp())
}

// ----------------------------------------------------------------- per-day
// The Team feature needs exact per-calendar-day history (not the rolling windows
// above) so daily/weekly/monthly totals sum without overlap. We emit the most
// granular unit — (day, project, model) — which the team DB stores directly.

/// One (UTC day, project, model) usage bucket. `tokens` is the sum of the four
/// components; `cost` is priced via the bundled table.
#[derive(Clone)]
pub struct UsageRow {
    pub day: String, // YYYY-MM-DD (UTC)
    pub provider: String,
    pub account_key: String,
    pub billing_key: String,
    pub account_label: String,
    pub attribution_status: String,
    pub project: String,
    pub model: String,
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_create: i64,
    pub unattributed: i64,
    pub tokens: i64,
    pub cost: f64,
    /// Unix seconds of the latest activity in this (day, project) — drives
    /// "current project" and member staleness.
    pub last_active: i64,
}

#[derive(Default)]
struct ProjAcc {
    models: HashMap<String, Totals>,
    last_active: i64,
}

/// Exact per-(calendar-day, project, model) Claude Code usage over the inclusive
/// day range [`start_day`, `end_day`] (both "YYYY-MM-DD", UTC). Computed from
/// message timestamps, so daily/weekly/monthly sums never overlap. Synchronous
/// (file IO) — call via `spawn_blocking`.
pub fn collect_rows(start_day: &str, end_day: &str) -> Vec<UsageRow> {
    let projects_dir = crate::credentials::claude_config_dir()
        .map(|d| d.join("projects"))
        .unwrap_or_default();
    let files = session_files(&projects_dir);
    let attributions = crate::account::attribution_snapshot();

    // Keep account in the aggregation key: one person can use several logins in
    // the same project/model/day, and Team billing must not merge them.
    let mut acc: HashMap<(String, String, String, String, String, String), ProjAcc> =
        HashMap::new();

    let pricing = Pricing::loaded();
    for event in collect_events(&files) {
        let Some(day) = day_string(event.ts) else {
            continue;
        };
        if day.as_str() < start_day || day.as_str() > end_day {
            continue;
        }
        let attribution = attributions.attribution("claude", event.ts);
        let e = acc
            .entry((
                day,
                event.project,
                attribution.account_key,
                attribution.billing_key,
                attribution.account_label,
                attribution.status,
            ))
            .or_default();
        e.models.entry(event.model.clone()).or_default().add_priced(
            event.usage,
            &event.model,
            &pricing,
            event.ts,
        );
        if event.ts > e.last_active {
            e.last_active = event.ts;
        }
    }

    let mut rows: Vec<UsageRow> = Vec::new();
    for ((day, project, account_key, billing_key, account_label, attribution_status), pa) in acc {
        let last_active = pa.last_active;
        for (model, t) in pa.models {
            let cache_create = t.cache_create_5m + t.cache_create_1h;
            let tokens = t.input + t.output + t.cache_read + cache_create;
            let cost = t.cost().map(|c| c.total()).unwrap_or(0.0);
            rows.push(UsageRow {
                day: day.clone(),
                provider: "claude".into(),
                account_key: account_key.clone(),
                billing_key: billing_key.clone(),
                account_label: account_label.clone(),
                attribution_status: attribution_status.clone(),
                project: project.clone(),
                model,
                input: t.input,
                output: t.output,
                cache_read: t.cache_read,
                cache_create,
                unattributed: 0,
                tokens,
                cost,
                last_active,
            });
        }
    }
    rows.sort_by(|a, b| a.day.cmp(&b.day).then(b.tokens.cmp(&a.tokens)));
    rows
}

/// Final path component of a working directory: "/Users/me/projects/app" →
/// "app". The label shown for a project.
pub fn project_name(cwd: &str) -> String {
    let trimmed = cwd.trim_end_matches(['/', '\\']);
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    if name.is_empty() {
        "unknown".to_string()
    } else {
        name.to_string()
    }
}

/// "YYYY-MM-DD" (UTC) for a unix timestamp.
fn day_string(ts: i64) -> Option<String> {
    DateTime::<Utc>::from_timestamp(ts, 0).map(|dt| dt.format("%Y-%m-%d").to_string())
}

/// Best-effort project label from the encoded `~/.claude/projects/<dir>` name,
/// used only when a row lacks `cwd`. The dir encodes the cwd with separators
/// replaced by '-', so we take the trailing segment.
fn encoded_dir_name(file: &Path) -> String {
    file.parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|s| {
            s.trim_start_matches('-')
                .rsplit('-')
                .next()
                .unwrap_or(s)
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

pub fn window_label(window_secs: i64) -> &'static str {
    match window_secs {
        86_400 => "last 24h",
        604_800 => "last 7 days",
        2_592_000 => "last 30 days",
        _ => "recent",
    }
}

/// `claude-opus-4-8` → "Opus 4.8", `claude-3-5-sonnet-20240620` → "Sonnet 3.5".
/// Gemini IDs use their model name and version in the same per-model views.
pub fn display_name(id: &str) -> String {
    if id == "antigravity-unknown" {
        return "Unknown Antigravity model".into();
    }
    if id.starts_with("gemini-") {
        return id.split('-').map(capitalize).collect::<Vec<_>>().join(" ");
    }
    if !id.to_lowercase().starts_with("claude") {
        return id.to_string();
    }
    let mut parts: Vec<String> = id.split('-').map(|s| s.to_string()).collect();
    // Drop a trailing date stamp like "20251001".
    while let Some(last) = parts.last() {
        if last.len() >= 6 && last.chars().all(|c| c.is_ascii_digit()) {
            parts.pop();
        } else {
            break;
        }
    }
    if parts.first().map(|s| s.to_lowercase()) == Some("claude".to_string()) {
        parts.remove(0);
    }

    let families = ["opus", "sonnet", "haiku"];
    let Some(fam_idx) = parts
        .iter()
        .position(|p| families.contains(&p.to_lowercase().as_str()))
    else {
        return id.to_string();
    };
    let family = capitalize(&parts[fam_idx]);
    let version: Vec<String> = parts
        .iter()
        .enumerate()
        .filter(|(i, p)| *i != fam_idx && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        .map(|(_, p)| p.clone())
        .collect();
    if version.is_empty() {
        family
    } else {
        format!("{} {}", family, version.join("."))
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_requests_do_not_become_one_long_context_request() {
        let mut total = Totals::default();
        let request = Totals {
            input: 100_000,
            output: 10_000,
            ..Default::default()
        };
        for _ in 0..10 {
            total.add_priced(request, "claude-haiku-5-5", &Pricing::bundled(), 0);
        }
        assert_eq!(total.input, 1_000_000);
        assert!((total.cost().unwrap().total() - 0.15).abs() < 1e-9);
    }

    #[test]
    fn project_name_takes_final_path_component() {
        assert_eq!(project_name("/Users/me/projects/app"), "app");
        assert_eq!(project_name("/Users/me/projects/app/"), "app"); // trailing slash
        assert_eq!(project_name("C:\\work\\thing"), "thing"); // windows separators
        assert_eq!(project_name("solo"), "solo");
        assert_eq!(project_name("/"), "unknown");
        assert_eq!(project_name(""), "unknown");
    }

    #[test]
    fn repeated_assistant_rows_keep_final_usage_only() {
        let text = concat!(
            "{\"type\":\"assistant\",\"timestamp\":\"2026-07-28T00:00:00Z\",\"cwd\":\"/tmp/app\",",
            "\"message\":{\"id\":\"msg_1\",\"model\":\"claude-fable-5\",\"usage\":{\"input_tokens\":10,\"output_tokens\":2}}}\n",
            "{\"type\":\"assistant\",\"timestamp\":\"2026-07-28T00:00:01Z\",\"cwd\":\"/tmp/app\",",
            "\"message\":{\"id\":\"msg_1\",\"model\":\"claude-fable-5\",\"usage\":{\"input_tokens\":10,\"output_tokens\":7}}}\n",
            "{\"type\":\"assistant\",\"timestamp\":\"2026-07-28T00:00:02Z\",\"cwd\":\"/tmp/app\",",
            "\"message\":{\"id\":\"msg_2\",\"model\":\"claude-fable-5\",\"usage\":{\"input_tokens\":3,\"output_tokens\":1}}}\n",
        );
        let events = parse_events(text, "fallback");
        assert_eq!(events.len(), 2);
        let totals = events.iter().fold(Totals::default(), |mut acc, e| {
            acc.add_totals(e.usage);
            acc
        });
        assert_eq!(totals.input, 13);
        assert_eq!(totals.output, 8);
    }
}
