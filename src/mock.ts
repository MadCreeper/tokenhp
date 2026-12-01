// Mock data for the showcase / test tool. Activated by the `?mock` URL flag
// (see main.ts), this lets the full UI render in a plain browser — every theme
// and both tabs — with no Keychain read, no network, and no Tauri runtime.
// Run `npm run dev` and open http://localhost:1420/?mock=1 (or /showcase.html).

import type { CalendarReport, LocalReport, TeamConfig, TeamReport, UsageReport } from "./types";

export function mockLive(): UsageReport {
  const iso = (ms: number) => new Date(Date.now() + ms).toISOString();
  return {
    source_label: "Live quota",
    details: [],
    windows: [
      { title: "5-Hour", window_minutes: 300, utilization: 0.51, remaining: 0.49, resets_at: iso((2 * 3600 + 45 * 60) * 1000), trailing: null, eta_secs: 35 * 60, machine_share: 0.34, others_share: 0.17, share_confidence: 0.82, window_budget: 42 },
      { title: "Weekly", window_minutes: 10080, utilization: 0.43, remaining: 0.57, resets_at: iso(26 * 3600 * 1000), trailing: null, eta_secs: null, machine_share: 0.30, others_share: 0.13, share_confidence: 0.25, window_budget: 380 },
      // Per-model weekly cap (no device-share fit for scoped windows). A
      // disabled Extra-usage window is no longer emitted at all (hidden bar).
      { title: "Weekly (Fable)", window_minutes: 10080, utilization: 0.12, remaining: 0.88, resets_at: iso(26 * 3600 * 1000), trailing: null, eta_secs: null, machine_share: null, others_share: null, share_confidence: null, window_budget: null },
    ],
  };
}

export function mockCodexLive(): UsageReport {
  const iso = (ms: number) => new Date(Date.now() + ms).toISOString();
  return {
    source_label: "Codex quota",
    details: [
      { label: "Credits", value: "1,248 remaining" },
      { label: "Plan limit", value: "Pro Lite" },
    ],
    windows: [
      {
        title: "Weekly",
        window_minutes: 10_080,
        utilization: 0.37,
        remaining: 0.63,
        resets_at: iso(3 * 24 * 3600 * 1000),
        trailing: null,
        eta_secs: 2 * 24 * 3600,
        machine_share: 0.37,
        others_share: 0,
        share_confidence: 0.88,
        window_budget: 320,
      },
    ],
  };
}

export function mockGeminiLive(): UsageReport {
  return {
    source_label: "Antigravity quota · agy",
    details: [],
    windows: [
      { title: "Gemini Models · 5-Hour", remaining: 0.62, minutes: 300 },
      { title: "Gemini Models · Weekly", remaining: 0.81, minutes: 10080 },
    ].map(({title, remaining, minutes}) => ({
      title, remaining, utilization: 1 - remaining, window_minutes: minutes,
      resets_at: new Date(Date.now() + minutes * 30_000).toISOString(),
      trailing: null, eta_secs: null, machine_share: null, others_share: null,
      share_confidence: null, window_budget: null,
    })),
  };
}

const MOCK_OPUS = { id: "claude-opus-4-8", display_name: "Opus 4.8", input: 104846, output: 1665621, cache_read: 164691850, cache_create: 9091429, unattributed: 0, total: 175553746, max_component: 164691850, cost: { input: 0.52, output: 41.64, cache_read: 82.35, cache_create: 90.91, total: 215.42 } };
const MOCK_HAIKU = { id: "claude-haiku-4-5", display_name: "Haiku 4.5", input: 4231, output: 88210, cache_read: 12450000, cache_create: 410000, unattributed: 0, total: 12952441, max_component: 12450000, cost: { input: 0.0, output: 0.44, cache_read: 1.25, cache_create: 0.51, total: 2.2 } };
const MOCK_GPT = { id: "gpt-5.5", display_name: "GPT-5.5", input: 9158, output: 293, cache_read: 29312, cache_create: 0, unattributed: 0, total: 38763, max_component: 29312, cost: null };

const MOCK_NEON = { id: "gemini-4-neon", display_name: "Gemini 4 Neon", input: 8000, output: 2000, cache_read: 40000, cache_create: 0, unattributed: 0, total: 50000, max_component: 40000, cost: { input: 0.024, output: 0.030, cache_read: 0.006, cache_create: 0, total: 0.060 } };
const MOCK_FLASH = { id: "gemini-3.8-flash", display_name: "Gemini 3.8 Flash", input: 10000, output: 1000, cache_read: 20000, cache_create: 0, unattributed: 0, total: 31000, max_component: 20000, cost: { input: 0.0075, output: 0.00375, cache_read: 0.0015, cache_create: 0, total: 0.01275 } };

export const MOCK_LOCAL: LocalReport = {
  source_label: "Local API usage · last 24h",
  apps: [
    { id: "claude-code", display_name: "Claude Code", kind: "equivalent", models: [MOCK_OPUS, MOCK_HAIKU], total: MOCK_OPUS.total + MOCK_HAIKU.total, cost: 217.62 },
    { id: "codex", display_name: "Codex", kind: "equivalent", models: [MOCK_GPT], total: MOCK_GPT.total, cost: null },
    { id: "antigravity", display_name: "Antigravity", kind: "equivalent", models: [MOCK_NEON, MOCK_FLASH], total: MOCK_NEON.total + MOCK_FLASH.total, cost: MOCK_NEON.cost.total + MOCK_FLASH.cost.total },
  ],
  combined: [MOCK_OPUS, MOCK_HAIKU, MOCK_NEON, MOCK_GPT, MOCK_FLASH],
  // A long list (12) so the showcase exercises the expand→scroll behavior.
  projects: [
    { project: "hp_bar", tokens: 112_400_000, cost: 138.2 },
    { project: "perf_bench_llm_tco", tokens: 48_900_000, cost: 61.05 },
    { project: "src-tauri", tokens: 21_300_000, cost: 14.8 },
    { project: "find-my-stuff", tokens: 12_700_000, cost: 9.4 },
    { project: "glm5_perf_test", tokens: 8_900_000, cost: 6.1 },
    { project: "backend", tokens: 5_600_000, cost: 3.55 },
    { project: "dotfiles", tokens: 3_900_000, cost: 2.2 },
    { project: "scratch", tokens: 2_600_000, cost: 1.5 },
    { project: "sunjichen", tokens: 1_400_000, cost: 2.49 },
    { project: "notes", tokens: 980_000, cost: 0.61 },
    { project: "infra", tokens: 540_000, cost: 0.33 },
    { project: "sandbox", tokens: 210_000, cost: 0.12 },
  ],
};

export const MOCK_TEAM_CONFIG: TeamConfig = {
  enabled: true,
  ssh_host: "team.example.com",
  ssh_user: "hpbar",
  ssh_port: 22,
  ssh_password: "",
  db_host: "127.0.0.1",
  db_port: 5432,
  db_name: "hpbar",
  db_user: "hpbar",
  team_name: "Rhodes Island",
  member_id: "member-eyja",
  identity_version: 2,
  legacy_member_id: "eyja-example-com",
  display_name: "Eyja",
  share_tokens: true,
  share_cost: true,
  share_project: true,
  share_account: true,
  account_label_mode: "full",
  interval_secs: 1800,
  backfill_days: 90,
  top_projects: 5,
};

const teamNeon = { model: MOCK_NEON.id, display_name: MOCK_NEON.display_name, tokens: MOCK_NEON.total, cost: MOCK_NEON.cost.total };

export const MOCK_TEAM: TeamReport = {
  team_name: "Rhodes Island",
  range: "week",
  generated_at: new Date().toISOString(),
  models: [
    { id: "claude-fable-5", display_name: "Fable 5", tokens: 760_000_000 },
    { id: "gpt-5.6-terra", display_name: "GPT-5.6 Terra", tokens: 120_000_000 },
    { id: teamNeon.model, display_name: teamNeon.display_name, tokens: teamNeon.tokens },
  ],
  accounts: [
    {
      provider: "claude",
      account_key: "claude-account-shared",
      account_label: "shared@gmail.com",
      tokens: 500_000_000,
      cost: 76,
    },
    {
      provider: "claude",
      account_key: "claude-account-private",
      account_label: "private@outlook.com",
      tokens: 180_000_000,
      cost: 33,
    },
    {
      provider: "codex",
      account_key: "codex-account-team",
      account_label: "codex-team@example.com",
      tokens: 120_000_000,
      cost: 6,
    },
  ],
  members: [
    {
      member_id: "member-eyja",
      identity_version: 2,
      is_legacy: false,
      display_name: "Eyja",
      tokens: 500_000_000 + teamNeon.tokens,
      cost: 83 + teamNeon.cost,
      current_project: "tokenhp",
      last_seen_secs: 45,
      is_stale: false,
      is_self: true,
      by_model: [
        { model: "claude-fable-5", display_name: "Fable 5", tokens: 400_000_000, cost: 78 },
        { model: "gpt-5.6-terra", display_name: "GPT-5.6 Terra", tokens: 100_000_000, cost: 5 },
        { ...teamNeon },
      ],
      by_project: [
        { project: "tokenhp", tokens: 360_000_000, cost: 62 },
        { project: "unknown", tokens: teamNeon.tokens, cost: teamNeon.cost, by_model: [{ ...teamNeon }] },
      ],
      by_account: [
        {
          provider: "antigravity", account_key: "unknown", billing_key: "unknown",
          account_label: "Unknown account", attribution_status: "unknown",
          tokens: teamNeon.tokens, cost: teamNeon.cost, by_model: [{ ...teamNeon }],
        },
        {
          provider: "claude",
          account_key: "claude-account-shared",
          billing_key: "claude-billing-shared",
          account_label: "shared@gmail.com",
          attribution_status: "exact",
          tokens: 220_000_000,
          cost: 45,
          by_model: [
            { model: "claude-fable-5", display_name: "Fable 5", tokens: 220_000_000, cost: 45 },
          ],
        },
        {
          provider: "claude",
          account_key: "claude-account-private",
          billing_key: "claude-billing-private",
          account_label: "private@outlook.com",
          attribution_status: "exact",
          tokens: 180_000_000,
          cost: 33,
          by_model: [
            { model: "claude-fable-5", display_name: "Fable 5", tokens: 180_000_000, cost: 33 },
          ],
        },
        {
          provider: "codex",
          account_key: "codex-account-team",
          billing_key: "codex-billing-team",
          account_label: "codex-team@example.com",
          attribution_status: "exact",
          tokens: 100_000_000,
          cost: 5,
          by_model: [
            { model: "gpt-5.6-terra", display_name: "GPT-5.6 Terra", tokens: 100_000_000, cost: 5 },
          ],
        },
      ],
    },
    {
      member_id: "member-amiya",
      identity_version: 2,
      is_legacy: false,
      display_name: "Amiya",
      tokens: 300_000_000,
      cost: 32,
      current_project: "backend",
      last_seen_secs: 320,
      is_stale: false,
      is_self: false,
      by_model: [
        { model: "claude-fable-5", display_name: "Fable 5", tokens: 280_000_000, cost: 31 },
        { model: "gpt-5.6-terra", display_name: "GPT-5.6 Terra", tokens: 20_000_000, cost: 1 },
      ],
      by_project: [{ project: "backend", tokens: 210_000_000, cost: 21 }],
      by_account: [
        {
          provider: "claude",
          account_key: "claude-account-shared",
          billing_key: "claude-billing-shared",
          account_label: "shared@gmail.com",
          attribution_status: "exact",
          tokens: 280_000_000,
          cost: 31,
          by_model: [
            { model: "claude-fable-5", display_name: "Fable 5", tokens: 280_000_000, cost: 31 },
          ],
        },
        {
          provider: "codex",
          account_key: "codex-account-team",
          billing_key: "codex-billing-team",
          account_label: "codex-team@example.com",
          attribution_status: "exact",
          tokens: 20_000_000,
          cost: 1,
          by_model: [
            { model: "gpt-5.6-terra", display_name: "GPT-5.6 Terra", tokens: 20_000_000, cost: 1 },
          ],
        },
      ],
    },
    {
      member_id: "kal-tsit-example-com",
      identity_version: 1,
      is_legacy: true,
      display_name: "Kal'tsit",
      tokens: 80_000_000,
      cost: 12,
      current_project: "legacy-client",
      last_seen_secs: 180,
      is_stale: false,
      is_self: false,
      by_model: [
        { model: "claude-fable-5", display_name: "Fable 5", tokens: 80_000_000, cost: 12 },
      ],
      by_project: [{ project: "legacy-client", tokens: 80_000_000, cost: 12 }],
      by_account: [
        {
          provider: "claude",
          account_key: "unknown",
          billing_key: "unknown",
          account_label: "Unknown account",
          attribution_status: "unknown",
          tokens: 80_000_000,
          cost: 12,
          by_model: [
            { model: "claude-fable-5", display_name: "Fable 5", tokens: 80_000_000, cost: 12 },
          ],
        },
      ],
    },
  ],
};

// Keep each mock member's model/project totals consistent for filter previews.
for (const member of MOCK_TEAM.members) {
  member.by_project = [{
    project: member.current_project ?? "Other projects",
    tokens: member.tokens,
    cost: member.cost,
    by_model: member.by_model.map((m) => ({ ...m, cost_complete: true })),
  }];
}


export function mockCalendar(source: "local" | "team", year: number): CalendarReport {
  const entries: CalendarReport["entries"] = [];
  const today = new Date().toISOString().slice(0, 10);
  for (let month = 0; month < 12; month++) {
    const days = new Date(Date.UTC(year, month + 1, 0)).getUTCDate();
    for (let day = 1; day <= days; day++) {
      const date = `${year}-${String(month + 1).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
      if (date > today || day % 6 === 0) continue;
      const weight = ((day * 7 + month * 11) % 17 + 1) / 100;
      if (source === "local") {
        for (const app of MOCK_LOCAL.apps) for (const m of app.models) entries.push({
          day: date, model: m.id, display_name: m.display_name, tool: app.id,
          member: "", member_id: "", account_key: "", account_label: "",
          tokens: Math.round(m.total * weight), cost: m.cost ? m.cost.total * weight : null,
        });
      } else {
        for (const member of MOCK_TEAM.members) for (const a of member.by_account) for (const m of a.by_model) entries.push({
          day: date, model: m.model, display_name: m.display_name, tool: "",
          member: member.display_name, member_id: member.member_id, account_key: a.account_key, account_label: a.account_label,
          tokens: Math.round(m.tokens * weight), cost: m.cost * weight,
        });
      }
    }
  }
  return { year, entries };
}


// Distinct ranges exercise the same interactions as real Team reads.
export function mockTeam(range: "day" | "week" | "month"): TeamReport {
  const report = structuredClone(MOCK_TEAM);
  report.range = range;
  const factor = range === "day" ? 1 : range === "week" ? 4 : 12;
  const scale = (value: { tokens: number; cost?: number }) => {
    value.tokens *= factor;
    if (value.cost !== undefined) value.cost *= factor;
  };
  for (const member of report.members) {
    scale(member);
    member.by_model.forEach(scale);
    member.by_project.forEach(p => { scale(p); p.by_model?.forEach(scale); });
    member.by_account.forEach(a => { scale(a); a.by_model.forEach(scale); });
  }
  report.models.forEach(scale);
  report.accounts.forEach(scale);
  return report;
}
