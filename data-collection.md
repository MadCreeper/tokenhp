# Data Collection & Privacy

How HPBar gathers the numbers it shows, and what happens to that data.

**Short version:** HPBar is local-first. It reads usage data already written by
Claude Code, Codex, OpenClaw, Antigravity and Gemini CLI. Local activity comes
from session files. Live quota uses the selected provider’s signed-in account. HPBar has no
telemetry, analytics, hosted backend, or HPBar account, and it never extracts,
stores, or transmits prompt/response content.

Live quota uses Anthropic, OpenAI, or the installed agy CLI’s Google connection.
GitHub supplies rate tables and app updates. Team uses your configured SSH/Postgres host.
Team is off by default.

---

## The two axes

The UI has two axes, and this doc follows them:

- **Subscription** — a provider's plan quota as draining bars (Claude, Codex, …).
- **API** — per-model token usage from local logs, where each tool is tagged
  **`equivalent`** (a subscription priced at API rates, for comparison — Claude
  Code, Codex) or **`real`** (actual metered API-key spend — OpenClaw).

Across both axes HPBar primarily reads local files. The exceptions are listed
under [Network destinations](#network-destinations).

---

## What HPBar reads

### 1. Subscription quota

**Claude — provider quota request:**

- **Request:** `GET https://api.anthropic.com/api/oauth/usage`
  ([src-tauri/src/usage.rs](src-tauri/src/usage.rs))
- **Sent with it:** `Authorization: Bearer <your Claude OAuth token>`,
  `anthropic-beta: oauth-2025-04-20`, `User-Agent: claude-code/<version>`,
  `Content-Type: application/json`.
- **Body:** none — no identifiers beyond the token above.
- **Response:** your quota windows (percent used + reset times). The same
  endpoint and data Claude Code's own `/usage` view uses. The destination is
  **Anthropic — your provider** — not HPBar or any third party.

**Codex** reads the signed-in account’s backend quota and falls back to a recent local session snapshot. [Codex quota reader](src-tauri/src/codexquota.rs)

**Gemini Quota** runs the installed agy CLI’s headless `/usage` command. Google added headless slash-command handling in agy 1.1.11. HPBar checks the version before invoking it and enables slash commands for that invocation. The CLI handles authentication and reports each group’s remaining fraction or balance and reset time. Use a current agy release for live quota. [Google’s headless CLI reference](https://antigravity.google/docs/cli/headless/) · [Antigravity quota reader](src-tauri/src/agyquota.rs)

### 2. Local token usage — read from disk

The **API** view aggregates per-model token counts from the session logs your
CLI tools already write locally. Each tool is a small adapter
([src-tauri/src/tools.rs](src-tauri/src/tools.rs)):

| Tool | `kind` | Files read | Records parsed |
|------|--------|-----------|----------------|
| Claude Code | equivalent | `~/.claude/projects/**/*.jsonl` | assistant messages → `message.usage` |
| Codex | equivalent | `~/.codex/sessions/**/*.jsonl` | `token_count` events → `last_token_usage` |
| OpenClaw | real | `~/.openclaw/agents/**/sessions/*.trajectory.jsonl` | `model.completed` events → `data.usage` |

#### Google clients

| Tool | Session files under the user’s home directory | Usage records |
|------|-----------------------------------------------|---------------|
| Antigravity Desktop | `.gemini/antigravity/brain/*/.system_generated/logs/transcript.jsonl` and the `antigravity-ide` layout | Token-bearing planner responses and checkpoints, identified by session and step |
| agy CLI | `.gemini/antigravity-cli/brain/*/.system_generated/logs/transcript.jsonl` | Shares the Antigravity tool with Desktop. A matching conversation ID and step is counted once across both. |
| Gemini CLI | `.gemini/tmp/<project>/chats/session-*.json[l]` and subagent JSONL files | Assistant message token records, deduplicated by message ID. `GEMINI_CLI_HOME` can override the home directory. |

On macOS, the transcripts in Antigravity Desktop 2.34 and agy 1.5 contained a metered planner response for every token-bearing generation found in their conversation databases. HPBar reads the transcript once, using `transcript_full.jsonl` only when the regular file is unavailable. Older unmetered conversations cannot supply historical totals. Checkpoints without model identity appear under `antigravity-unknown`.

Antigravity reports uncached input and cache reads separately. Gemini CLI includes cache reads in its input counter and reports thinking separately from generated text. HPBar accounts for these differences before applying per-request API rates. Local, Calendar, and opt-in Team use the same counts. The daily pricing sync imports Gemini models and explicitly listed preview and latest aliases. Antigravity effort selections use the matching model in the refreshed catalog. An exact separately priced variant takes precedence. The transcripts supply no reliable historical login or project label to these readers, so Team attributes these rows to an unknown account and project. [Google session reader](src-tauri/src/googlestats.rs) · [Gemini CLI session writer](https://github.com/google-gemini/gemini-cli/blob/main/packages/core/src/services/chatRecordingService.ts)

From each record HPBar extracts **only**:

- token counts (input, output, cache-read, cache-write),
- the model identifier (e.g. `claude-opus-4-8`, `gpt-5.5`, `deepseek-v4-pro`),
- the timestamp (to filter by your selected 24h / 7d / 30d window),
- the working-directory label needed for the optional project breakdown.

> **HPBar does not extract, store, log, or transmit any prompt or response
> content.** The parsers pull out the usage numbers above and discard everything
> else in the line. These logs are read, aggregated in memory, priced with a
> bundled rate table, and rendered in the popover. Aggregate fields leave the
> computer only if you explicitly enable Team sharing.

New tools (Hermes, …) plug in as additional local adapters under the same rule:
local files in; token-count aggregates out.

### 3. Account identity and attribution

On the Subscription view, the footer can show which login a machine uses
([src-tauri/src/account.rs](src-tauri/src/account.rs)), read from local files:

- **Claude** — email from `~/.claude.json` (`oauthAccount.emailAddress`); plan
  from the stored credential's `subscriptionType` / `rateLimitTier` (e.g.
  "Max 20×").
- **Codex** — email + plan from the `id_token` JWT claims in `~/.codex/auth.json`.
  HPBar decodes the token's claims **for display only — no signature
  verification, no network**.

HPBar also keeps local account observation epochs in
`…/HPBar/account-history.json`. Each epoch contains a deterministic hashed
account/billing identifier, the display label, provider, and observation
timestamps — never an OAuth token. (A deterministic hash groups the same account
across machines; it should be treated as pseudonymous, not anonymous.) A
historical event is assigned only when its timestamp falls inside an observed
epoch. History from before HPBar observed the login, offline gaps, and ambiguous
switches are shown as **Unknown account**, rather than guessed.

### 4. Optional Team sharing

Team is disabled by default. If enabled, HPBar opens an SSH tunnel to the host
you configure and writes aggregate rows to your Postgres database:

- installation member UUID and display name;
- UTC day, provider, model, aggregate token components and optional estimated
  cost;
- optional project label;
- optional hashed account/billing keys and account label.

No prompts, responses, OAuth tokens, or Codex tokens are uploaded. `member_id`
is generated per installation and is not derived from the shared login, so two
people using one account remain separate members. Account labels default to a
masked email when account sharing is enabled; settings can choose full, masked,
or hidden. Account sharing itself defaults off. Turning it off suppresses both
labels and stable account/billing hashes. Saving a changed sharing scope pushes
a replacement snapshot immediately, so an earlier privacy choice does not leave
stale `Hidden account` rows in the UI.

During a rolling upgrade, v1 members remain visible with a legacy marker and
continue using the original aggregate table. Their model totals are available,
but account-level splitting is deliberately unavailable because v1 never
recorded account attribution. v2 keeps account-aware rows separately and writes
a collapsed compatibility mirror for old clients. Once a v2 installation names
its v1 predecessor, the new UI suppresses that predecessor row to avoid counting
the same backfilled history twice.

---

## Where the Claude token comes from

HPBar never logs in itself — it reuses the token Claude Code already saved and
**only reads** it ([src-tauri/src/credentials.rs](src-tauri/src/credentials.rs)):

| OS | Source | Prompt? |
|----|--------|---------|
| macOS | Keychain item `Claude Code-credentials` (via the OS keychain) | once per token rotation |
| Linux / Windows | `~/.claude/.credentials.json` (plaintext, written by Claude Code) | never |

- The token is **read-only**. HPBar never modifies, re-writes, or refreshes it
  (when it expires, you refresh it by using Claude Code).
- It is held **in memory only**, re-read from storage just when it's missing or
  near expiry — never copied to a file by HPBar.
- It is sent **only** as the `Authorization` header to `api.anthropic.com`
  (Subscription #1) and nowhere else.

The Codex `id_token` in `~/.codex/auth.json` is likewise read-only and is never
sent anywhere. Only decoded, non-secret identity fields may enter the local
account history and, subject to Team privacy settings, aggregate Team rows.

---

## Network destinations

- **`api.anthropic.com`** — automatic Claude quota polling, authorized with the
  existing Claude token.
- **`chatgpt.com`** supplies Codex live quota.
- **Google Antigravity** supplies the quota that agy requests when Gemini is selected in Live.
- **`raw.githubusercontent.com`** — periodic (at most once per 24 hours, or once
  per hour if Local, Calendar or Team reports an unrecognized model) conditional `ETag` fetch
  of HPBar's curated `pricing.json` table. Carries no usage, model, or account
  data; falls back silently to the bundled table offline.
- **`api.github.com` and GitHub release asset hosts** — only when you open the
  Update page to check, or explicitly download an installer.
- **Your configured SSH/Postgres host** — only when Team is enabled or you press
  Test Connection. The tunnel encrypts the Postgres connection.

HPBar does not send telemetry or analytics to its maintainers and has no hosted
HPBar backend.

---

## What HPBar does **not** do

- ❌ No telemetry, analytics, crash reporting, or "phone-home."
- ❌ No HPBar account or hosted HPBar server.
- ❌ No extracting, storing, or transmitting prompt/response content from sessions.
- ❌ No uploading aggregate usage unless Team is explicitly enabled.

## What HPBar writes to disk

HPBar writes small local state needed for its features:

- UI preferences in the webview's local storage (theme, selected view/provider,
  pin state, update channel, and animation baselines);
- quota/burn-rate and device-share sample histories;
- `account-history.json`, described above;
- `team-config.json` when Team settings are saved. SSH-key use stores no secret,
  but an optional SSH password is stored there in plaintext if you enter one;
- `pricing-cache.json` and `pricing-cache-meta.json` — the locally cached copy
  and `ETag` metadata of the curated model rate table fetched from GitHub;
- a downloaded installer when you explicitly choose Download & Install;
- an OS autostart entry when you enable Open at Login.

Raw session content and OAuth tokens are not copied into these files. Aggregate
local usage is otherwise computed on demand.

It also *optionally reads* a user-provided pricing override at
`…/HPBar/pricing.json` if you create one ([src-tauri/src/pricing.rs](src-tauri/src/pricing.rs));
HPBar reads it but never writes it.

---

## Data-flow at a glance

```
  Live
    Claude login    → Anthropic quota
    Codex login     → OpenAI quota (recent local snapshot available offline)
    Signed-in agy   → Google Antigravity quota
                   → remaining balance and reset times in the popover

  Local
    Claude Code, Codex, OpenClaw, Antigravity, agy and Gemini CLI sessions
                   → token counts, model and timestamp
                   → per-request pricing and on-device aggregation

  Optional Team (off by default):
  aggregate day/member/provider/account/model rows
                  └─ SSH tunnel ──> your Postgres
```

Local aggregates cross the network only through the
opt-in Team path above. Update checks are separate and carry no usage data.

---

## Verify it yourself

HPBar is open source and unsigned by design — you can check every claim here:

- **Network:** provider quota HTTP is in
  [src-tauri/src/usage.rs](src-tauri/src/usage.rs), GitHub pricing refresh HTTP
  is in [src-tauri/src/pricing.rs](src-tauri/src/pricing.rs), GitHub update HTTP
  is in [src-tauri/src/update.rs](src-tauri/src/update.rs), and Team SSH/Postgres
  code is in [src-tauri/src/team/db.rs](src-tauri/src/team/db.rs).
- **Local parsing:** the adapters in [src-tauri/src/tools.rs](src-tauri/src/tools.rs)
  (→ `localstats.rs`, `codexstats.rs`, `openclawstats.rs`, `googlestats.rs`) show exactly which
  fields are read (token counts, model id, timestamp) and that content fields are
  never touched.
- **Headless check:** `cargo run --example local_check` prints the aggregated
  per-tool / per-model token totals straight from your local logs, and
  `cargo run --example codex_check` does the same for Codex — both with no network
  access, the same numbers the API view shows.

If behavior and this document ever disagree, the code is the source of truth —
please open an issue.
