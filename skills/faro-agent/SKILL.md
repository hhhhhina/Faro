---
name: faro-agent
description: Use when reading schedules, checking free time slots, managing settings/lists/habits/tasks, running atomic batch plans, attaching anti-procrastination prep drafts, managing wishes/memories/brain dumps, or connecting via MCP stdio/HTTP using the local Faro CLI (`faro`).
---

# Faro · 澄屿 Agent CLI & MCP (`faro`)

Use the native `faro` binary to inspect and control the user's local **Faro · 澄屿** workspace. Commands probe the running desktop host (`FaroApp.exe`) over localhost IPC (`127.0.0.1` + Bearer token from `%APPDATA%/DidaLike/ipc.json`, or `DIDA_IPC_FILE`) so UI views, window backdrops, reminders, and LAN sync update live, and fall back transparently to direct SQLite WAL when the desktop host is closed.

Always pass `--json` for machine-readable output.

> [!IMPORTANT]
> **Security & offline-first boundaries:**
> - All operations run locally with zero overseas cloud dependencies.
> - Raw AI API keys, MCP bearer tokens, vault recovery codes, and WebDAV passwords are never leaked by `settings` or `sync` commands.
> - `ai_provider` and secret keys (`api_key`, `read_token`, `read_write_token`, `mcp_access_config`, `sync_vault_key`, `sync_webdav_config`, `recovery_code`, `password`) are strictly rejected in `update_settings` / `reset_settings` and `faro settings set` / `reset`.
> - Windows autostart registers `"<FaroApp.exe>" --silent` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Faro` — **`faro.exe` is never registered for autostart**.

## MCP Server (Pure Rust, Zero Node Dependency)

Faro exposes a JSON-RPC 2.0 MCP server (`serverInfo.name = "faro-mcp"`, protocol `2024-11-05`) with **39 tools** over two local channels:

1. **Stdio MCP (`faro mcp`)** — For Antigravity, Claude Desktop, Codex, Cursor, or local MCP hosts:
   ```powershell
   faro mcp
   # Or target an isolated SQLite DB:
   faro --db D:\path\to\dida.db mcp
   ```
   - **Live host proxy & hot-reload:** For each incoming JSON-RPC request line, `faro mcp` first probes `ipc.json` + `GET /health` (accepting `"app": "faro"` and legacy `"app": "didalike"`). When the desktop host is running (and `--db`/`DIDA_DB_PATH` isn't isolating away from IPC without `DIDA_IPC_FILE`), `faro mcp` forwards the request to `POST http://127.0.0.1:<port>/mcp` with the local Bearer token — opening SQLite lazily only on fallback, so live UI state, backdrops, and reminders hot-reload immediately with zero competing DB handle.
   - **Offline fallback:** When the host is closed, `faro mcp` opens SQLite WAL directly with `ReadWrite` scope and standalone `CliMcpHostOps` (Windows `Faro` Run-key autostart and custom sound import into `<db_dir>/sounds/custom.<ext>`).
   - Reads newline-delimited JSON-RPC 2.0 requests from `stdin` and writes responses to `stdout`. Notifications (such as `notifications/initialized`, or HTTP `202 Accepted`) emit zero output; logs never pollute `stdout`.

2. **Desktop Host Streamable HTTP (`POST http://127.0.0.1:<port>/mcp`)** — Served directly by the resident `FaroApp.exe` process even when the main window is closed to tray:
   - Authenticate via `Authorization: Bearer <token>` using either a configured `read` / `read_write` MCP token (from Settings → AI & Memory / MCP) or the local IPC token from `ipc.json` (`ReadWrite` scope).
   - `read` tokens may call only Read tools; ReadWrite tools return JSON-RPC error `-32003` (`insufficient scope: read-only token`).
   - Successful writes trigger live UI refresh, appearance backdrop updates, and reminder scheduler reloads. Notifications return `202 Accepted`.

### Available MCP Tools (39)

**Read Tools (13):**
- `get_settings` — Read `sections` (`theme`, `local_appearance`, `preferences`, `reminder_settings`, `ai_provider_public`, `autostart`); omits secrets.
- `list_tasks` — Filter by `view` (`inbox|today|next7|completed|trash`), `date`, `list_id`, `tag`, `include_done`, `include_deleted`, `tz`.
- `get_task` — Fetch a single task by `task_id` with tags and reminders.
- `get_calendar_range` — Projected scheduled/all-day items, focus sessions, and habit strips (`from`, `to`, `tz`).
- `find_free_slots` — Free time blocks in work hours (`from`, `to`, `work_start`, `work_end`, `min_minutes`, `tz`).
- `list_lists` — Folders, lists, and tags with open task counts.
- `list_habits` — Habits and daily status/streaks (`date`, `include_archived`, `tz`).
- `get_focus_stats` — Focus session totals (`range`: `today|24h|7d|30d`, or `from_ms` + `to_ms`, `tz`).
- `get_wish_summary` — Dual-track economy balances, WIP status, locked T3 wish progress, and wishes (`date`, `include_archived`).
- `get_focus_brief` — Distilled `<=200`-char brief with focus tasks, stuck tasks, pending dumps, objective facts, memories, and economy status (`date`, `tz`).
- `list_memories` — User-visible semantic agent memories (`include_muted`).
- `list_brain_dumps` — Pending or all brain dump queue entries (`include_resolved`).
- `list_undo_history` — Recent undoable batches for both tasks and settings (`limit`: `1..=100`, default `20`).

**ReadWrite Tools (26):**
- Settings:
  - `update_settings` — Partial merge update for `theme`, `local_appearance`, `preferences`, `reminder_settings`, and/or `autostart` (undoable; rejects `ai_provider` and secrets).
  - `reset_settings` — Reset `section` (`theme|local_appearance|preferences|reminder_settings|all`) to defaults (undoable).
- Tasks & Planning:
  - `create_task` — Create task with optional `reminders`, `reminder_message`, `recurrence_rule_json`, `quadrant_override`, `resistance_level`, `micro_step_0`, `prep_draft_md`, `waiting_reason`, `subtasks`.
  - `update_task` — Partial task update (`null` clears nullable fields, including `reminder_message`, `recurrence_rule_json`, `list_id`, `start_at`, `end_at`, etc.).
  - `delete_task` — Soft-delete a task to Trash (undoable).
  - `restore_task` — Restore a soft-deleted task from Trash.
  - `complete_task` — Complete a task or recurring `occurrence_key` (optional `claim_reward`).
  - `diagnose_task` — Zero-guilt overdue diagnosis: `split_smaller`, `move_waiting`, `swap_two_min`, `send_to_cold`.
  - `attach_prep_draft` — Attach `micro_step_0`, `prep_draft_md`, and/or `resistance_level` (undoable).
  - `batch_plan` — Atomic multi-op plan (`ops`, `summary`, `dry_run`, `strict`, `tz`).
  - `undo_batch` — Revert `batch_id` (or latest non-undone batch).
- Lists:
  - `create_list` — Create task list (`name`, `folder_id`, `color`, `icon`, `sort_order`).
  - `update_list` — Update task list (`folder_id`, `color`, `icon` accept `null` to clear).
  - `delete_list` — Soft-delete task list (detaches tasks to Inbox).
- Habits:
  - `create_habit` — Create habit (`name`, `frequency`, `target_count`, `section`, `reminder_time`, `color`, `icon`, `sort_order`).
  - `update_habit` — Update habit (`reminder_time`, `color`, `icon` accept `null` to clear; supports `is_archived`).
  - `archive_habit` — Archive or unarchive (`habit_id`, `archived`).
  - `checkin_habit` — Record check-in delta (`habit_id`, `date`, `delta`).
- Wishes:
  - `create_wish` — Create `t1|t2|t3` wish (`title`, `tier`, `cost`, `action_url`, `lock_t3`).
  - `update_wish` — Update wish (`title`, `tier`, `cost`, `status`, `action_url`).
  - `delete_wish` — Soft-delete wish.
  - `redeem_wish` — Redeem T1/T2 from `spend_balance` or T3 from `dream_balance`.
- Memories & Brain Dumps:
  - `upsert_memory` — Add or update semantic preference memory (`topic`, `summary`, `source_agent`).
  - `update_memory` — Update memory (`memory_id`, `topic`, `summary`, `muted`).
  - `delete_memory` — Soft-delete memory.
  - `ingest_brain_dump` — Add raw brain dump or resolve an existing `dump_id` into tasks (`raw_text`, `dump_id`, `resolve_immediately`, `tasks`, `source`, `source_agent`, `tz`).

## Settings JSON Schema Sections

| Section | Synced? | Key Fields |
| :--- | :--- | :--- |
| `theme` | Yes | `preset_id`, `color_mode` (`light\|dark\|system`), `accent_color` (`#RRGGBB`), `corner_radius` (`sharp\|standard\|rounded`), `font_scale` (`0.85..=1.35`), `density` (`compact\|comfortable`), `visible_modules` (`today`, `next_7_days`, `calendar`, `eisenhower`, `habits`, `pomodoro`), `glass_style` (`liquid\|frosted`), `ambient_mode` (`silk\|aurora\|dots\|minimal`) |
| `local_appearance` (alias `local`) | No | `background_image_path`, `background_blur_px` (`0..=100`), `background_dim_opacity` (`0..=1`), `window_opacity` (`0..=1`), `widget_styles` (map of widget style objects; `null` deletes entry), `sidebar_mode` (`expanded\|collapsed\|capsule`) |
| `preferences` | Yes | `desk_calendar_mode` (`day\|month`), `animation_level` (`smooth\|vivid\|minimal`), `reminder_title_template`, `reminder_body_template`, `reminder_snooze_presets` (`1..=6` ints in `1..=1440`), `reminder_auto_escalate_on_snooze`, `default_focus_minutes` (`5..=180`), `default_break_minutes` (`1..=60`), `default_icebreaker_minutes` (`1..=30`), `default_task_priority`, `default_task_resistance`, `default_task_reminder_mode`, `default_all_day_reminder_time` (`HH:MM`), `default_task_list_id`, `sound_effects_enabled`, `calendar_default_mode` (`day\|week\|month`), `calendar_show_lunar` |
| `reminder_settings` (alias `reminders`) | No | `policy`, `windows_popup_enabled`, `windows_popup_for_soft`, `windows_popup_for_strong`, `windows_system_toast_enabled`, `windows_system_toast_for_soft`, `windows_system_toast_for_strong`, `windows_popup_steal_focus`, `windows_soft_popup_auto_close_sec` (`null`/`0` or `5..=300`), `sound_preset`, `strong_sound_preset` (`chime_soft\|bell_crisp\|marimba\|zen_bowl\|alarm_pulse\|custom\|silent`), `sound_volume` (`0..=1`), `custom_sound_file`, `custom_sound_name`, `import_custom_sound_path` (write-only patch key: imports `mp3\|wav\|ogg\|m4a\|flac` `<= 5 MB`), `android_local_alarm_enabled`, `android_calendar_sync_enabled`, `android_calendar_id`, `android_calendar_reminder_minutes` (`0..=1440`), `android_calendar_sync_all_day`, `android_calendar_sync_horizon_days` (`7..=90`) |
| `autostart` | Host OS | Boolean (Windows HKCU `Run\Faro` -> `"<FaroApp.exe>" --silent`) |
| `ai_provider_public` | Read-only | Masked AI provider status returned by `get_settings` only (no raw API key). |

Template placeholders supported by `reminder_title_template` / `reminder_body_template`: `{{任务名}}`, `{{时间}}`, `{{日期}}`, `{{清单}}`, `{{优先级}}`, `{{抗拒度}}`, `{{第0步}}`, `{{自定义语}}`.

## Global Flags, Environment & Exit Codes

- `--json` — Emit a single UTF-8 JSON envelope to stdout.
- `--db <PATH>` — Override the SQLite database path (also honors `DIDA_DB_PATH`). When explicitly set without `DIDA_IPC_FILE`, default `ipc.json` is skipped so isolated runs never hit a live desktop DB.
- `--tz <IANA_TZ>` — Timezone for parsing and display (default: `DIDA_TZ` or `Asia/Shanghai`).

Environment variables:
- `DIDA_DB_PATH` — Default database path override.
- `DIDA_IPC_FILE` — Explicit `ipc.json` path override (checked with a 100 ms `/health` probe; falls back cleanly to SQLite WAL if stale or closed).
- `DIDA_TZ` — Default timezone override.

Exit codes:
- `0` — Success (`ok: true`, including `--dry-run` previews with conflicts).
- `2` — Domain/input rejection: schedule conflict under `--strict`, forbidden setting key, validation error, not found, or already-undone `batch_id` (`ok: false`).
- `1` — Unexpected runtime, IO, IPC transport, or database error (`ok: false`).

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

Conflict entries inside `conflicts` contain `existing_task_id`, `existing_title`, `overlap_start`, and `overlap_end`.

## Recommended Planning Workflow

1. **Gather context (read-only):**
   ```powershell
   faro agent brief --json
   faro agenda --from 2026-12-25 --to 2026-12-31 --json
   faro free-slots --from 2026-12-25 --to 2026-12-31 --work-hours 09:00-22:00 --min-minutes 30 --json
   faro habits status --date today --json
   faro focus stats --range 7d --json
   faro list --inbox --json
   ```
2. **Preview atomically:** Pipe UTF-8 JSON to `faro batch --stdin --dry-run --json` and inspect `conflicts` and `warnings`.
3. **Commit atomically:** Run `faro batch --stdin --strict --json` (rolls back everything and exits `2` on conflict).
4. **Report `batch_id`:** Always surface `batch_id` so the user can revert the entire change with `faro undo <batch_id>`.

## Full `faro` CLI Reference

### Settings (`faro settings`)
- `faro settings get [--section theme|local|local_appearance|preferences|reminders|reminder_settings|all] --json`
- `faro settings set [--json '<PATCH>'] [--file <PATH>] [--color-mode light|dark|system] [--calendar-mode day|month] [--animation-level smooth|vivid|minimal] [--sound-preset <PRESET>] [--strong-sound-preset <PRESET>] [--sound-volume <0..1>] [--win-toast <BOOL>] [--win-popup <BOOL>] [--autostart <BOOL>]`
  - At least one patch source or flag is required. Flags merge on top of `--file` / `--json '<PATCH>'`.
  - When requesting JSON output alongside a patch string, pass the global output flag before `settings` (e.g. `faro --json settings set --json '{"theme":{"accent_color":"#f97316"}}'`) or use `--patch-json '<PATCH>' --json`.
  - All SQLite settings mutations record a `batch_id` reversible via `faro undo <batch_id>`.
- `faro settings reset --section theme|local_appearance|preferences|reminder_settings|all --json` (accepts short aliases `local` and `reminders`).

### Lists (`faro lists` — plural; `faro list` remains task listing)
- `faro lists ls --json`
- `faro lists add <NAME> [--color <HEX>] [--icon <ICON>] [--folder <FOLDER_ID>] --json`
- `faro lists update <ID> [--name <NAME>] [--color <HEX>|--clear-color] [--icon <ICON>|--clear-icon] [--folder <FOLDER_ID>|--clear-folder] --json`
- `faro lists delete <ID> --json`

### Habits (`faro habits`, alias `faro habit`)
- `faro habits status [--date <DATE>] --json` — Daily status, `today_count`, `completed`, and `current_streak` (default `today`).
- `faro habits ls [--include-archived] --json`
- `faro habits add <NAME> [--frequency daily|weekly|weekdays:1,3,5|times_per_week:N] [--target <N>] [--section morning|afternoon|evening|anytime] [--reminder-time HH:MM] [--color <HEX>] [--icon <ICON>] --json`
- `faro habits update <ID> [--name <NAME>] [--frequency <FREQ>] [--target <N>] [--section <S>] [--reminder-time HH:MM|--clear-reminder-time] [--color <HEX>|--clear-color] [--icon <ICON>|--clear-icon] [--archived <BOOL>] --json`
- `faro habits archive <ID> [--unarchive] --json`
- `faro habits checkin <ID> [--date <DATE>] [--delta <N>] --json`

### Read Commands (Tasks, Agenda, Slots, Focus, History)
- `faro agenda --from <DATE> --to <DATE> --json` (`DATE` accepts `YYYY-MM-DD`, `today`, `tomorrow`, `yesterday`).
- `faro list [--inbox|--today|--next7|--completed|--trash] [--date <DATE>] [--list <NAME_OR_ID>] [--tag <TAG>] [--priority none|low|medium|high] [--include-done] [--include-deleted] --json`
- `faro show <ID> --json`
- `faro tags --json`
- `faro free-slots --from <DATE> --to <DATE> [--work-hours HH:MM-HH:MM] [--min-minutes N] --json`
- `faro focus stats [--range 7d|30d|24h|today] [--from <DATE> --to <DATE>] --json`
- `faro history [--limit N] --json`

### Write Commands (Undoable)
- `faro add <TITLE> [--start <DT>] [--end <DT>] [--all-day] [--list <NAME_OR_ID>] [--parent <TASK_ID>] [--notes <TEXT>] [--priority none|low|medium|high] [--tag <TAG>...] [--remind <SPEC>...] [--reminder-message <TEXT>] [--repeat <RULE>] [--dry-run] [--strict] --json`
- `faro update <ID> [--title <T>] [--notes <TEXT>] [--list <NAME_OR_ID>|--clear-list] [--priority P] [--start <DT>] [--end <DT>] [--all-day|--no-all-day] [--tag <TAG>...] [--remind <SPEC>...] [--reminder-message <TEXT>|--clear-reminder-message] [--repeat <RULE>|--clear-repeat] [--dry-run] [--strict] --json`
- `faro done <ID> [--occurrence YYYY-MM-DD] [--dry-run] [--strict] --json`
- `faro reschedule <ID> [--start <DT>] [--end <DT>] [--date <DATE>] [--dry-run] [--strict] --json`
- `faro delete <ID> [--dry-run] [--strict] --json`
- `faro task restore <ID> --json` — Restore a soft-deleted task from Trash.
- `faro batch (--file <PATH> | --stdin) [--summary <TEXT>] [--dry-run] [--strict] --json`
- `faro undo [BATCH_ID] --json`

### Anti-Procrastination, Economy, Memory & Brain Dumps
- `faro agent brief [--date <DATE>] --json`
- `faro task attach-prep <ID> [--step0 <TEXT>] [--draft <MD>] [--resistance l1|l2|l3] [--source-agent <AGENT>] --json`
- `faro task diagnose <ID> --action split_smaller|move_waiting|swap_2min|send_to_cold [--detail <TEXT>] --json`
- `faro wish list [--include-archived] --json`
- `faro wish add <TITLE> --tier t1|t2|t3 --cost <N> [--url <URL>] --json`
- `faro wish redeem <ID> --json`
- `faro wish summary [--date <DATE>] --json`
- `faro memory list [--include-muted] --json`
- `faro memory add --topic <TOPIC> --summary <TEXT> [--source <AGENT>] --json`
- `faro dump add <TEXT> [--source <SOURCE>] --json`
- `faro dump list [--include-resolved] --json`
- `faro dump resolve <ID> [--source-agent <AGENT>] --json`

### Import, Backup & Sync
- `faro import ticktick --file <PATH> [--dry-run] [--allow-duplicates] --json`
- `faro import ics --file <PATH> [--list <NAME_OR_ID>] [--dry-run] [--allow-duplicates] --json`
- `faro backup export [--out <PATH>] --json`
- `faro backup restore --file <PATH> [--mode merge|replace] --json`
- `faro sync status --json`
- `faro sync recovery-code [--show | --import <CODE>] --json`
- `faro sync devices [--all | --revoke <DEVICE_ID>] --json`
- `faro sync lan discover [--timeout-ms <MS>] --json`
- `faro sync lan pair --host <HOST:PORT> --code <6DIGIT> [--secret <SECRET>] [--name <NAME>] [--platform <PLATFORM>] --json`
- `faro sync lan sync [--host <HOST:PORT>] --json`
- `faro sync webdav config [--enable|--disable] [--url <URL>] [--username <U>] [--password <P>|--clear-password] [--root <PATH>] [--interval <SEC>] --json`
- `faro sync webdav test --json`
- `faro sync now --json`

### Atomic Batch Payload Format (`faro batch --file <PATH> | --stdin`)

Pass either a JSON array of operations or `{ "summary": "...", "ops": [...] }`. Nullable fields in `update.patch` leave values unchanged when omitted and clear them when set to `null`. Timestamps accept integer epoch milliseconds or RFC3339 / local datetime strings resolved in `--tz`.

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
      "reminders": [{ "offset_minutes": -15, "mode": "soft" }],
      "reminder_message": "先打开本周记录文档"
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
