---
name: dida-agent
description: Use when reading schedules, checking free time slots, inspecting habits or focus stats, creating or rescheduling tasks, running atomic batch plans, attaching anti-procrastination prep drafts, managing wishes/memories/brain dumps, or connecting via MCP stdio/HTTP using the local Faro / DidaLike CLI (`faro` / `dida`).
---

# Faro · 澄屿 / DidaLike Agent CLI & MCP (`faro` / `dida`)

Use the native `faro` (or `dida`) binary to inspect and modify the user's local Faro / DidaLike database. Both binaries are compiled from `dida-cli` and share identical commands and flags. Commands connect to the running Windows desktop app over localhost IPC (`127.0.0.1` + Bearer token from `%APPDATA%/DidaLike/ipc.json`) so UI views, reminders, and LAN sync update immediately, and fall back transparently to direct SQLite WAL when the desktop app is closed.

Always pass `--json` for machine-readable output.

## MCP Server (Pure Rust, Zero Node Dependency)

Faro exposes a full JSON-RPC 2.0 MCP server over two local channels:

1. **Stdio MCP (`faro mcp` / `dida mcp`)** — For Antigravity, Claude Desktop, Codex, Cursor, or local MCP hosts:
   ```powershell
   faro mcp
   # Or target an isolated SQLite DB:
   faro --db D:\path\to\dida.db mcp
   ```
   - Reads newline-delimited JSON-RPC 2.0 requests from `stdin` and writes responses to `stdout` (notifications such as `notifications/initialized` emit zero output; logs never pollute `stdout`).
   - Runs with `ReadWrite` scope locally; every mutating tool tags `source_agent` and integrates with the Undo History log.

2. **Desktop Host Streamable HTTP (`POST http://127.0.0.1:<port>/mcp`)** — Served directly by the resident Rust desktop host even when the main window is closed:
   - Authenticate via `Authorization: Bearer <token>` using either the configured `read` / `read_write` token (from Settings → AI & Memory / MCP) or the local IPC token in `%APPDATA%/DidaLike/ipc.json` (`ReadWrite` scope).
   - `read` tokens may call read-only tools; write tools return JSON-RPC error `-32003` (`insufficient scope: read-only token`).
   - Successful writes emit `dida://data-changed` so the desktop UI refreshes live. Notifications return `202 Accepted`.

**Available MCP Tools (12):**
- Read-only: `get_focus_brief`, `list_tasks`, `get_wish_summary`, `list_memories`, `list_brain_dumps`
- Read/Write (undoable / synced): `attach_prep_draft`, `create_task`, `complete_task`, `diagnose_task`, `ingest_brain_dump`, `upsert_memory`, `redeem_wish`

## Global Flags & Exit Codes

- `--json` — Emit a single UTF-8 JSON envelope to stdout.
- `--db <PATH>` — Override the SQLite database path (also honors `DIDA_DB_PATH`). When explicitly set without `DIDA_IPC_FILE`, default `%APPDATA%/DidaLike/ipc.json` is skipped so isolated runs never hit a live GUI database.
- `--tz <IANA_TZ>` — Timezone for date/time parsing and local display strings (default: `DIDA_TZ` or `Asia/Shanghai`).

Environment overrides:
- `DIDA_DB_PATH` — Default database path override.
- `DIDA_IPC_FILE` — Explicit `ipc.json` path override (checked with a 100ms `/health` probe; falls back cleanly to SQLite WAL if stale or closed).

Exit codes:
- `0` — Success (`ok: true`, including `--dry-run` previews with conflicts).
- `2` — Domain/input rejection: schedule conflict under `--strict`, validation error, not found, or already-undone `batch_id` (`ok: false`).
- `1` — Unexpected runtime, IO, IPC auth/transport, or database error (`ok: false`).

## Standard JSON Envelope

Every `--json` command emits:

```json
{
  "ok": true,
  "data": { ... },
  "conflicts": [],
  "warnings": [],
  "batch_id": "019...",
  "error": null
}
```

Conflict entries inside `conflicts` contain:

```json
{
  "existing_task_id": "019...",
  "existing_title": "Morning Focus",
  "overlap_start": 1766626200000,
  "overlap_end": 1766628000000
}
```

## Recommended Planning Workflow

Follow this 4-step loop whenever building or adjusting a schedule for the user:

1. **Gather context (read-only):**
   ```powershell
   dida agenda --from 2026-12-25 --to 2026-12-31 --json
   dida free-slots --from 2026-12-25 --to 2026-12-31 --work-hours 09:00-22:00 --min-minutes 30 --json
   dida habits status --date today --json
   dida focus stats --range 7d --json
   ```
   Also inspect `dida list --inbox --json` if unscheduled tasks should be placed into free slots.

2. **Preview with `--dry-run`:**
   Pipe your proposed plan as UTF-8 JSON to `dida batch --stdin --dry-run --json`. Inspect `conflicts` and `warnings`. Adjust overlapping times until `conflicts` is empty (or confirm intentional overlaps with the user).

3. **Commit atomically with `batch`:**
   Run `dida batch --stdin --strict --json` (or omit `--strict` only if the user explicitly approved overlaps). Under `--strict`, any conflict rolls back the entire transaction and exits with code `2`.

4. **Report `batch_id`:**
   Always include the returned `batch_id` in your summary so the user can revert the entire change with `dida undo <batch_id>` or one click in the desktop app's Undo History drawer.

## Read Commands

- `dida agenda --from <DATE> --to <DATE> --json` — Projected scheduled items, all-day items, focus sessions, and habit strips (`DATE` accepts `YYYY-MM-DD`, `today`, `tomorrow`, `yesterday`). Timed and all-day entries include `title`, `priority`, `list_id`, `tags`, and local RFC3339 timestamps (`start_at_local`, `end_at_local`).
- `dida list [--inbox|--today|--next7|--completed|--trash] [--date <DATE>] [--list <NAME_OR_ID>] [--tag <TAG>] [--priority none|low|medium|high] [--include-done] [--include-deleted] --json`
  - Passing `--date <DATE>` without a view flag implies the `today` view anchored to `<DATE>`; `--date` cannot be combined with `--inbox`, `--completed`, or `--trash` (exits with code `2`).
- `dida show <ID> --json`
- `dida tags --json` — List active tags with open task counts.
- `dida free-slots --from <DATE> --to <DATE> [--work-hours HH:MM-HH:MM] [--min-minutes N] --json` — Defaults: `09:00-22:00`, `30` minutes.
- `dida habits status [--date <DATE>] --json` — Default: `today`. Includes `today_count`, `completed`, and `current_streak`.
- `dida focus stats [--range 7d|30d|24h|today] [--from <DATE> --to <DATE>] --json` — Default: `7d`. Returns total duration, countdown/countup split, and per-task totals.
- `dida history [--limit N] --json` — LIFO batch undo log (default limit `20`).

## Write Commands (All Undoable)

Every mutating command executes through `PlanningEngine::execute_batch` (source `"cli"`) so it detects conflicts, supports `--dry-run` and `--strict`, and records a `batch_id`.

- `dida add <TITLE> [--start <DT>] [--end <DT>] [--all-day] [--list <NAME_OR_ID>] [--parent <TASK_ID>] [--notes <TEXT>] [--priority none|low|medium|high] [--tag <TAG>...] [--remind <SPEC>...] [--repeat <RULE>] [--dry-run] [--strict] --json`
  - `<DT>` accepts epoch ms, RFC3339 (`2026-12-25T14:00:00+08:00`), local datetime (`2026-12-25 14:00`), or date-only (`2026-12-25`, `today`, `tomorrow`). When `--start` includes a date and time, `--end` may be just `HH:MM` on the same date.
  - `--remind` accepts comma-separated or repeated `<mode>:<offset>[m|h|d]` or `<mode>@HH:MM`, e.g. `soft:-15m,strong:0m` or `soft@09:00`.
  - `--repeat` accepts a `RecurrenceRule` JSON string or presets: `daily`, `weekly:1,3,5`, `cn_workday`, `cn_holiday`.
- `dida update <ID> [--title <T>] [--notes <TEXT>] [--list <NAME_OR_ID>|--clear-list] [--priority P] [--start <DT>] [--end <DT>] [--all-day|--no-all-day] [--tag <TAG>...] [--remind <SPEC>...] [--repeat <RULE>|--clear-repeat] [--dry-run] [--strict] --json`
- `dida done <ID> [--occurrence YYYY-MM-DD] [--dry-run] [--strict] --json`
  - On a recurring task, omitting `--occurrence` automatically resolves the pending occurrence (earliest pending occurrence in `anchor..=today`, or `start_date`) and records a `task_occurrences` row so the master task stays `todo` instead of completing the entire series. Pass `--occurrence YYYY-MM-DD` to complete a specific occurrence, or errors with exit code `2` if no anchor/occurrence can be resolved.
- `dida reschedule <ID> [--start <DT>] [--end <DT>] [--date <DATE>] [--dry-run] [--strict] --json`
- `dida delete <ID> [--dry-run] [--strict] --json`
- `dida undo [BATCH_ID] --json` — Reverts the specified batch, or the latest un-reverted batch if omitted. Calling `undo` twice on the same `batch_id` exits with code `2`.

## Import & Backup Commands

- `dida import ticktick --file <PATH> [--dry-run] [--allow-duplicates] --json` — Preview or import tasks exported from TickTick CSV. Skips duplicates by default; pass `--dry-run` to inspect `list_names`, `total_items`, `subtask_count`, `duplicate_count`, and `warnings` before committing, or `--allow-duplicates` to keep duplicate rows.
- `dida import ics --file <PATH> [--list <NAME_OR_ID>] [--dry-run] [--allow-duplicates] --json` — Preview or import `VEVENT` and `VTODO` items from an iCalendar (`.ics`) file into the target list (or Inbox when omitted). Skips duplicates by default; supports `--dry-run` and `--allow-duplicates`.
- `dida backup export [--out <PATH>] --json` — Export all synced domain data to lossless JSON. Prints raw JSON (inside `data.json` when `--json` is set) to stdout, or writes directly to `--out <PATH>` (creating parent directories as needed; JSON envelope `data` returns `{ "path", "bytes" }`).
- `dida backup restore --file <PATH> [--mode merge|replace] --json` — Restore a lossless JSON backup into the database (`merge` by default; `replace` overwrites existing data). Returns counts for `folders`, `lists`, `tasks`, `habits`, `habit_logs`, `focus_sessions`, and `theme_restored`.

## Sync Commands (`dida sync`)

- `dida sync status --json` — Show local `device_id`, `vault_fingerprint`, `latest_seq`, `paired_devices_count`, `lan_client` pairing status, and sanitized `webdav` config (use `dida sync devices --json` to list individual paired devices).
- `dida sync recovery-code [--show | --import <CODE>] --json` — Inspect the vault fingerprint, reveal the `DIDA1-...` recovery code (`--show`), or replace the vault key from an existing recovery code (`--import <CODE>`).
- `dida sync devices [--all | --revoke <DEVICE_ID>] --json` — List paired LAN devices (`--all` includes revoked entries) or revoke authorization for `<DEVICE_ID>`.
- `dida sync lan discover [--timeout-ms <MS>] --json` — Discover DidaLike LAN sync hosts advertising `_didalike._tcp.local.` via mDNS (default timeout `1500` ms).
- `dida sync lan pair --host <HOST:PORT> --code <6DIGIT> [--secret <SECRET>] [--name <NAME>] [--platform <PLATFORM>] --json` — Pair with a LAN sync host using a 6-digit pairing code (and optional shared pairing secret).
- `dida sync lan sync [--host <HOST:PORT>] --json` — Run an immediate bidirectional encrypted sync with the paired LAN host.
- `dida sync webdav config [--enable|--disable] [--url <URL>] [--username <U>] [--password <P>|--clear-password] [--root <PATH>] [--interval <SEC>] --json` — Configure WebDAV encrypted fallback sync (preserves the stored password unless replaced with `--password` or removed with `--clear-password`).
- `dida sync webdav test --json` — Verify WebDAV connectivity and credentials against the configured endpoint.
- `dida sync now --json` — Run enabled LAN and/or WebDAV sync immediately.

## Anti-Procrastination, Economy, Memory & Brain Dump Commands (M5–M6)

All subcommands below work identically with `faro` or `dida`:

- `faro agent brief [--date <DATE>] --json` — Return the distilled `<=200`-char `brief_text`, today's `focus_tasks`, `stuck_tasks`, `pending_dumps`, objective `facts`, `active_memories`, and `economy` summary without bloating agent context.
- `faro task attach-prep <ID> [--step0 <TEXT>] [--draft <MD>] [--resistance l1|l2|l3] [--source-agent <AGENT>] --json` — Attach a 5-minute `micro_step_0` and/or 30% head-start `prep_draft_md` to a task card (recorded in undo history with `batch_id`).
- `faro task diagnose <ID> --action split_smaller|move_waiting|swap_2min|send_to_cold [--detail <TEXT>] --json` — Apply a zero-guilt overdue diagnosis action (`swap_two_min` is also accepted as an alias for `swap_2min`; `send_to_cold` releases any WIP loot-bag hold).
- `faro wish list [--include-archived] --json` — List T1/T2/T3 wishes.
- `faro wish add <TITLE> --tier t1|t2|t3 --cost <N> [--url <URL>] --json` — Create a new wish in the reward pool.
- `faro wish redeem <ID> --json` — Redeem a T1/T2 wish from `spend_balance` or a T3 dream wish from `dream_balance`.
- `faro wish summary [--date <DATE>] --json` — Show `spend_balance`, `dream_balance`, `pending_hold_balance`, `wip_open_count`, `wip_overloaded`, `locked_t3_wish`, and `t3_progress_pct`.
- `faro memory list [--include-muted] --json` — List transparent semantic agent memories.
- `faro memory add --topic <TOPIC> --summary <TEXT> [--source <AGENT>] --json` — Upsert a semantic preference memory (default `--source cli`).
- `faro dump add <TEXT> [--source <SOURCE>] --json` — Append raw text to the asynchronous `brain_dump_queue`.
- `faro dump list [--include-resolved] --json` — List pending (or all) brain dump entries.
- `faro dump resolve <ID> [--source-agent <AGENT>] --json` — Resolve a pending brain dump into structured tasks (idempotent and undoable).

## Atomic Batch Format (`dida batch --file <PATH> | --stdin`)

Provide either a JSON array of operations or `{ "summary": "...", "ops": [...] }`. Fields omitted on `add` default cleanly (`notes_md: ""`, `priority: "none"`, `is_all_day: false`, `sort_order: 0`, `tags: []`, `reminders: []`). Timestamps (`start_at`, `end_at`) in `add`, `update.patch`, and `reschedule` accept either integer epoch milliseconds or RFC3339 / local datetime strings resolved with `--tz`. In `update.patch`, omitting a nullable field leaves it unchanged while passing explicit `null` clears it (`parent_task_id`, `list_id`, `quadrant_override`, `start_date`, `end_date`, `start_at`, `end_at`, `timezone`, `recurrence_rule_json`), and `recurrence_rule_json` is validated as a `RecurrenceRule` in both `add` and `update`.

```json
{
  "summary": "安排下周研发与复盘时间块",
  "ops": [
    {
      "op": "add",
      "title": "周报复盘",
      "start_date": "2026-12-25",
      "start_at": "2026-12-25T14:00:00+08:00",
      "end_at": "2026-12-25T15:30:00+08:00",
      "priority": "high",
      "tags": ["复盘"],
      "reminders": [{ "offset_minutes": -15, "mode": "soft" }]
    },
    {
      "op": "reschedule",
      "id": "<task-id>",
      "start_at": "2026-12-26T10:00:00+08:00",
      "end_at": "2026-12-26T11:00:00+08:00"
    },
    {
      "op": "done",
      "id": "<task-id>",
      "occurrence_key": "2026-12-25"
    },
    {
      "op": "delete",
      "id": "<task-id>"
    }
  ]
}
```
