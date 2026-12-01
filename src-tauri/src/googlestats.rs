//! Local usage from Antigravity Desktop, agy, and the separate Gemini CLI.
//! Deserialize metering fields only. A request is priced before day/model aggregation.
use crate::{
    localstats::{ModelCostDTO, ModelUsageDTO, UsageRow},
    pricing::{ModelCost, Pricing},
    tools::ToolAdapter,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
pub enum GoogleTool {
    Antigravity,
    GeminiCli,
}

pub const SOURCES: [GoogleTool; 2] = [GoogleTool::Antigravity, GoogleTool::GeminiCli];

struct Request {
    model: String,
    at: i64,
    input: i64,
    cached: i64,
    written: i64,
    output: i64,
    other: i64,
}

#[derive(Default)]
struct Totals {
    input: i64,
    cached: i64,
    written: i64,
    output: i64,
    other: i64,
    last_active: i64,
    cost: Option<ModelCost>,
}

impl Totals {
    fn tokens(&self) -> i64 {
        self.input + self.cached + self.written + self.output + self.other
    }

    fn add(&mut self, r: Request, pricing: &Pricing) {
        self.input += r.input;
        self.cached += r.cached;
        self.written += r.written;
        self.output += r.output;
        self.other += r.other;
        self.last_active = self.last_active.max(r.at);
        if let Some(c) =
            pricing.cost_request(&r.model, [r.input, r.output, r.cached, r.written, 0], r.at)
        {
            self.cost.get_or_insert_with(ModelCost::default).add(c);
        }
    }

    fn model(self, id: String) -> ModelUsageDTO {
        ModelUsageDTO {
            total: self.tokens(),
            max_component: self
                .input
                .max(self.cached)
                .max(self.written)
                .max(self.output)
                .max(self.other),
            display_name: crate::localstats::display_name(&id),
            id,
            input: self.input,
            cache_read: self.cached,
            output: self.output,
            cache_create: self.written,
            unattributed: self.other,
            cost: self.cost.filter(|_| self.other == 0).map(|c| ModelCostDTO {
                input: c.input,
                output: c.output,
                cache_read: c.cache_read,
                cache_create: c.cache_create,
                total: c.total(),
            }),
        }
    }
}

impl ToolAdapter for GoogleTool {
    fn id(&self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::GeminiCli => "gemini-cli",
        }
    }
    fn display_name(&self) -> &'static str {
        match self {
            Self::Antigravity => "Antigravity",
            Self::GeminiCli => "Gemini CLI",
        }
    }
    fn kind(&self) -> &'static str {
        "equivalent"
    }

    fn collect(&self, window_secs: i64) -> Vec<ModelUsageDTO> {
        let end = Utc::now().timestamp() + 1;
        let mut models: Vec<_> = self
            .scan(end.saturating_sub(window_secs), end, false)
            .into_iter()
            .map(|((_, id), totals)| totals.model(id))
            .collect();
        models.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.id.cmp(&b.id)));
        models
    }
}

impl GoogleTool {
    fn scan(&self, start: i64, end: i64, daily: bool) -> HashMap<(String, String), Totals> {
        let home = if matches!(self, Self::GeminiCli) {
            std::env::var_os("GEMINI_CLI_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        } else {
            None
        }
        .or_else(dirs::home_dir);
        let Some(home) = home else {
            return HashMap::new();
        };
        self.scan_at(&home.join(".gemini"), start, end, daily, &Pricing::loaded())
    }

    fn scan_at(
        &self,
        root: &Path,
        start: i64,
        end: i64,
        daily: bool,
        pricing: &Pricing,
    ) -> HashMap<(String, String), Totals> {
        let mut totals: HashMap<_, Totals> = HashMap::new();
        let mut add = |r: Request| {
            if !(start..end).contains(&r.at) {
                return;
            }
            let day = if daily {
                let Some(dt) = DateTime::<Utc>::from_timestamp(r.at, 0) else {
                    return;
                };
                dt.format("%Y-%m-%d").to_string()
            } else {
                String::new()
            };
            totals
                .entry((day, pricing.gemini_model_id(&r.model).to_owned()))
                .or_default()
                .add(r, pricing);
        };
        match self {
            Self::Antigravity => antigravity_requests(root, &mut add),
            Self::GeminiCli => gemini_requests(&root.join("tmp"), &mut add),
        }
        totals
    }

    pub fn rows(&self, start_day: &str, end_day: &str) -> Vec<UsageRow> {
        let midnight = |s: &str| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
                .map(|d| d.and_utc().timestamp())
        };
        let (Some(start), Some(end)) = (midnight(start_day), midnight(end_day)) else {
            return vec![];
        };
        self.scan(start, (end + 86400).min(Utc::now().timestamp() + 1), true)
            .into_iter()
            .map(|((day, model), t)| {
                let account = crate::account::UsageAttribution::unknown();
                UsageRow {
                    day,
                    model,
                    provider: match self {
                        Self::Antigravity => "antigravity",
                        Self::GeminiCli => "google",
                    }
                    .into(),
                    account_key: account.account_key,
                    account_label: account.account_label,
                    billing_key: account.billing_key,
                    attribution_status: account.status,
                    project: "unknown".into(),
                    input: t.input,
                    cache_read: t.cached,
                    output: t.output,
                    cache_create: t.written,
                    unattributed: t.other,
                    tokens: t.tokens(),
                    cost: t.cost.map_or(0.0, |c| c.total()),
                    last_active: t.last_active,
                }
            })
            .collect()
    }
}

fn timestamp(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.timestamp())
}

fn children(dir: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(dir).into_iter().flatten().flatten()
}

#[derive(Deserialize)]
struct MeteredStep {
    r#type: String,
    model: Option<String>,
    step_index: u64,
    created_at: String,
    input_tokens: Option<u32>,
    cache_read_tokens: Option<u32>,
    cache_write_tokens: Option<u32>,
    output_tokens: Option<u32>,
}

fn antigravity_requests(root: &Path, add: &mut impl FnMut(Request)) {
    let mut transcripts = Vec::new();
    for surface in ["antigravity", "antigravity-ide", "antigravity-cli"] {
        for session in children(&root.join(surface).join("brain")) {
            let logs = session.path().join(".system_generated/logs");
            let path = ["transcript.jsonl", "transcript_full.jsonl"]
                .into_iter()
                .map(|name| logs.join(name))
                .find(|p| p.is_file());
            if let Some(path) = path {
                transcripts.push((session.file_name(), path));
            }
        }
    }
    // A conversation can move between the desktop and CLI stores. Keep all
    // distinct steps, preferring the latest transcript when a step was updated.
    transcripts.sort_by_cached_key(|(_, path)| path.metadata().and_then(|m| m.modified()).ok());
    let mut steps = HashMap::new();
    for (session_id, path) in transcripts {
        let Ok(file) = File::open(path) else { continue };
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            let Ok(s) = serde_json::from_str::<MeteredStep>(&line) else {
                continue;
            };
            if !matches!(s.r#type.as_str(), "PLANNER_RESPONSE" | "CHECKPOINT") {
                continue;
            }
            let Some(at) = timestamp(&s.created_at) else {
                continue;
            };
            let (input, cached, written, output) = (
                s.input_tokens.unwrap_or(0),
                s.cache_read_tokens.unwrap_or(0),
                s.cache_write_tokens.unwrap_or(0),
                s.output_tokens.unwrap_or(0),
            );
            if input == 0 && cached == 0 && written == 0 && output == 0 {
                continue;
            }
            steps.insert(
                (session_id.clone(), s.step_index),
                Request {
                    at,
                    model: s
                        .model
                        .filter(|id| !id.trim().is_empty())
                        .unwrap_or_else(|| "antigravity-unknown".into()),
                    input: input.into(),
                    cached: cached.into(),
                    written: written.into(),
                    output: output.into(),
                    other: 0,
                },
            );
        }
    }
    for r in steps.into_values() {
        add(r)
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct GeminiTokens {
    input: u32,
    output: u32,
    cached: u32,
    thoughts: u32,
    tool: u32,
    total: u32,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct GeminiMessage {
    #[serde(rename = "$set")]
    snapshot: Option<Snapshot>,
    id: String,
    r#type: String,
    model: Option<String>,
    timestamp: String,
    tokens: Option<GeminiTokens>,
}

impl GeminiMessage {
    fn record(self, requests: &mut HashMap<String, Request>) {
        if let Some(snapshot) = self.snapshot {
            for m in snapshot.messages {
                m.record(requests);
            }
        }
        let (Some(t), Some(model), Some(at)) =
            (self.tokens, self.model, timestamp(&self.timestamp))
        else {
            return;
        };
        if self.r#type != "gemini" || self.id.is_empty() || model.trim().is_empty() {
            return;
        }
        let cached = i64::from(t.cached.min(t.input));
        let input = i64::from(t.input) - cached + i64::from(t.tool);
        let output = i64::from(t.output) + i64::from(t.thoughts);
        let known = input + cached + output;
        let other = (i64::from(t.total) - known).max(0);
        if known + other > 0 {
            requests.insert(
                self.id,
                Request {
                    model,
                    at,
                    input,
                    cached,
                    written: 0,
                    output,
                    other,
                },
            );
        }
    }
}

#[derive(Deserialize)]
struct Snapshot {
    messages: Vec<GeminiMessage>,
}

fn gemini_requests(root: &Path, add: &mut impl FnMut(Request)) {
    let mut files = Vec::new();
    for project in children(root) {
        for entry in children(&project.path().join("chats")) {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                // Subagent transcripts live one level below the main sessions.
                files.extend(
                    children(&path)
                        .map(|e| e.path())
                        .filter(|p| p.extension().is_some_and(|ext| ext == "jsonl")),
                );
            } else if path.file_name().and_then(|s| s.to_str()).is_some_and(|n| {
                n.starts_with("session-") && (n.ends_with(".json") || n.ends_with(".jsonl"))
            }) {
                files.push(path);
            }
        }
    }
    // Rewrites and forks can contain earlier copies of the same message.
    files.sort_by_cached_key(|p| p.metadata().and_then(|m| m.modified()).ok());
    let mut requests = HashMap::new();
    for path in files {
        let Ok(f) = File::open(&path) else { continue };
        let reader = BufReader::new(f);
        if path.extension().is_some_and(|ext| ext == "json") {
            if let Ok(snapshot) = serde_json::from_reader::<_, Snapshot>(reader) {
                for m in snapshot.messages {
                    m.record(&mut requests)
                }
            }
        } else {
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(m) = serde_json::from_str::<GeminiMessage>(&line) {
                    m.record(&mut requests);
                }
            }
        }
    }
    for r in requests.into_values() {
        add(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(path: &Path, data: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    #[test]
    fn desktop_and_agy_share_one_meter_across_transcript_copies_and_utc_days() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let logs = |surface: &str| {
            root.join(surface)
                .join("brain/session/.system_generated/logs")
        };
        let step = json!({"type":"PLANNER_RESPONSE","step_index":8, "created_at":"2024-03-01T00:30:00+01:00",
            "model":"gemini-4-neon-high","input_tokens":2,"cache_read_tokens":11,"output_tokens":4});
        let mut old = step.clone();
        old["step_index"] = 7.into();
        old["created_at"] = "2023-12-31T23:59:59Z".into();
        let checkpoint = json!({"type":"CHECKPOINT","step_index":9, "created_at":"2024-02-29T23:31:00Z","input_tokens":2});
        let desktop = format!("{old}\n{step}\n{step}\n{checkpoint}\n{{");
        write(&logs("antigravity").join("transcript.jsonl"), &desktop);
        write(&logs("antigravity").join("transcript_full.jsonl"), &desktop);
        write(&logs("antigravity-ide").join("transcript.jsonl"), &desktop);
        let mut cli = step.clone();
        cli["step_index"] = 10.into();
        cli["model"] = "new-upstream-model".into();
        cli["cache_write_tokens"] = 3.into();
        write(
            &logs("antigravity-cli").join("transcript_full.jsonl"),
            &format!("{step}\n{cli}"),
        );
        // Step indexes restart for each conversation, including on the same model.
        write(
            &root.join(
                "antigravity-cli/brain/second-session/.system_generated/logs/transcript.jsonl",
            ),
            &step.to_string(),
        );

        let pricing = Pricing::bundled();
        let start = timestamp("2024-02-29T00:00:00Z").unwrap();
        let scan =
            |daily| GoogleTool::Antigravity.scan_at(&root, start, start + 86400, daily, &pricing);
        let by_day = scan(true);
        assert_eq!(by_day.len(), 3);
        let neon = &by_day[&("2024-02-29".into(), "gemini-4-neon".into())];
        assert_eq!(
            (neon.input, neon.cached, neon.output, neon.tokens()),
            (4, 22, 8, 34)
        );
        assert!(neon.cost.is_some());
        let checkpoint = &by_day[&("2024-02-29".into(), "antigravity-unknown".into())];
        assert_eq!(checkpoint.tokens(), 2);
        assert!(checkpoint.cost.is_none());
        let unpriced = &by_day[&("2024-02-29".into(), "new-upstream-model".into())];
        assert_eq!(unpriced.tokens(), 20);
        assert!(unpriced.cost.is_none());
        assert_eq!(scan(false).values().map(Totals::tokens).sum::<i64>(), 56);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn gemini_snapshots_updates_forks_and_subagents_count_each_message_once() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let chats = root.join("tmp/project/chats");
        let m = json!({"type":"gemini","id":"response","model":"gemini-2.5-pro","timestamp":"2024-02-29T23:59:59Z",
            "tokens":{"input":100,"cached":80,"output":5,"thoughts":15,"tool":2,"total":125}});
        write(
            &chats.join("session-old.json"),
            &json!({"messages":[{"type":"user"},m]}).to_string(),
        );
        write(
            &chats.join("session-new.jsonl"),
            &format!("{m}\n{}\n{{", json!({"$set":{"messages":[m]}})),
        );
        let mut subagent = m.clone();
        subagent["id"] = "sub".into();
        subagent["tokens"] = json!({"input": 15});
        write(&chats.join("parent/worker.jsonl"), &subagent.to_string());
        let rows = GoogleTool::GeminiCli.scan_at(&root, 0, i64::MAX, false, &Pricing::bundled());
        let total = &rows[&(String::new(), "gemini-2.5-pro".into())];
        assert_eq!(
            (
                total.input,
                total.cached,
                total.output,
                total.other,
                total.tokens()
            ),
            (37, 80, 20, 3, 140)
        );
        fs::remove_dir_all(root).unwrap();
    }
}
