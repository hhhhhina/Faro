# Faro · 澄屿 M7 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver Faro M7 — full external AI control (39 typed MCP tools + CLI parity with live hot-reload and undo), dual-mode Home calendar (large-number 3D flip day ↔ small-number month jumping to Calendar day view), non-intrusive bottom-right Windows alerts with custom audio/templates/independent Toast toggle, Android HyperOS 4 `CalendarContract` sync & dynamic native alarm parity, progressive full-detail task creation, fluid direction-aware motion, and complete `Faro` user-facing branding cleanup.

**Architecture:** Introduce a strict two-tier typed configuration layer in `dida-core::settings` (`app_preferences` synced via M3 `app_meta` whitelist + Migration `0007` `tasks.reminder_message` LWW synced; `device_reminder_settings` strictly device-local alongside `local_appearance_config`), expose all non-secret settings and entity CRUD through 39 MCP tools + `faro` CLI (with `faro mcp` proxying live `ipc.json` host `/mcp` for instant UI refresh), position Windows alerts via Win32 `SPI_GETWORKAREA` + `WS_EX_NOACTIVATE`, add native Android `CalendarSyncManager` (`CUSTOM_APP_PACKAGE`-scoped `CalendarContract`) + dynamic `StrongAlarmActivity`, and upgrade React UI with `TaskComposerCard`, dual-mode `DeskCalendarCard`, `reminderSounds`, and `animation_level`-driven GPU-only motion.

**Tech Stack:** Rust (`dida-core`, `dida-ffi`, `dida-cli`, Tauri v2 `dida-app`), SQLite WAL, `windows-sys` (`Win32_UI_WindowsAndMessaging`, `Win32_System_Registry`), React 19 + TypeScript + Tailwind v4 + Zustand + `motion/react`, Android Kotlin (`CalendarContract`, `MediaPlayer`, `AlarmManager`, JNI).

**Spec:** [docs/superpowers/specs/2026-12-30-m7-ai-control-ux-reminders-design.md](file:///d:/didalike/docs/superpowers/specs/2026-12-30-m7-ai-control-ux-reminders-design.md)

## Global Constraints

- **Offline-first & zero overseas cloud**: Zero new network services or cloud notification relays; all reminder scheduling, audio playback, and calendar sync run locally.
- **No in-app AI chatbox/command bar**: External BYOA MCP (`faro mcp` / `POST /mcp`) and `faro` CLI remain the sole AI full-control surfaces.
- **Strict secret protection**: `sync_vault_key` / E2EE recovery code, `ai_provider_config.api_key`, `mcp_access_config` tokens, and `sync_webdav_config.password` are NEVER readable in plaintext or writable via MCP; `ai_provider` is strictly read-only in MCP.
- **Sync isolation**: Only `theme_config` and `app_preferences` may sync via `app_meta`; `device_reminder_settings`, `local_appearance_config`, and `desktop_exe_path` must NEVER write `sync_ops`, advance HLC, or leak into remote peers.
- **Resource & binary budgets**: Windows `FaroApp.exe --silent` stays WebView2 `0` processes / `0 MB`, Rust host Private `<= 11 MB`; Android `arm64-v8a` APK stays `<= 13 MB` with pure native Kotlin/XML (zero Compose/Glance/WorkManager); UI animations use GPU-composited `transform`/`opacity`/`clip-path` only (zero idle Canvas/rAF or full-page `filter: blur()`).
- **Faro branding everywhere user-facing**: All UI copy, tray menu/tooltip, child window titles, Windows Toast, backup filenames (`faro-backup-YYYY-MM-DD.json`), pairing URIs (`faro://pair?...` while keeping legacy `didalike://pair?...` parse compatibility), autostart registry entry (`Faro` + cleaning legacy `DidaLike`), MCP `serverInfo.name` (`"faro-mcp"`), and `skills/faro-agent/SKILL.md` use **Faro / `faro`**. Underlying DB path (`%APPDATA%/DidaLike/dida.db`), Android `applicationId` (`com.didalike.app`), and Rust crate directories stay backward-compatible for zero-data-loss upgrades.
- **Windows WebView2 STA deadlock safety**: All Tauri commands creating/modifying windows remain `pub async fn`; background threads spawn window creation via `tauri::async_runtime::spawn`.

## Review Focus

1. **MCP secret & path-traversal boundary**: Passing `ai_provider`, `mcp_access_config`, `sync_vault_key`, or `custom_sound_file: "../escape.mp3"` / `import_custom_sound_path` with disallowed extension or `> 5 MB` into `update_settings` must fail with `Validation` / `Unauthorized`, leave DB & disk untouched, and never return secrets. *(Pinned in Task 1 & Task 2)*
2. **Reminder template edge cases**: Rendering `render_reminder_text` when `reminder_message` is empty, template variables are empty or unknown (`{{unknown}}`), or task title contains XML-special chars (`<>&"'`) must never produce an empty body, raw `{{...}}` noise, or broken Toast XML. *(Pinned in Task 1 & Task 4)*
3. **Sync isolation of device-local settings**: Remote `sync_ops` attempting to inject `device_reminder_settings`, `local_appearance_config`, or `desktop_exe_path` into `app_meta` must be rejected, while `app_preferences` and `tasks.reminder_message` converge cleanly via field-level LWW. *(Pinned in Task 1)*
4. **NLP vs manual override race in `TaskComposerCard`**: Debounced `quickCaptureParse` responses arriving after a user manually picked date, time, priority, list, or tags must never overwrite those `manualDirty` fields. *(Pinned in Task 8)*
5. **Android calendar ownership & anti-double-alert guards**: `list_calendar_sync_events_json` and `CalendarSyncManager` must handle `android_local_alarm_enabled = false`, revoked `WRITE_CALENDAR` permission, and sync-off cleanup gracefully while touching ONLY `CUSTOM_APP_PACKAGE`-owned events. *(Pinned in Task 5)*

## File Structure Map

- **Core (`crates/dida-core`)**:
  - Create: `src/migrations/0007_m7_task_reminder_message.sql`, `src/settings.rs`
  - Modify: `src/db.rs`, `src/lib.rs`, `src/models.rs`, `src/repo/tasks.rs`, `src/reminders.rs`, `src/sync/engine.rs`, `src/io/backup.rs`, `src/planning/batch.rs`, `src/mcp.rs`, `src/ipc_protocol.rs`
- **CLI & Skill (`crates/dida-cli`, `skills/`)**:
  - Modify: `crates/dida-cli/src/commands.rs`, `crates/dida-cli/src/ipc_client.rs`, `crates/dida-cli/src/lib.rs`, `crates/dida-cli/src/output.rs`, `crates/dida-cli/Cargo.toml` (add `windows-sys` for Windows standalone autostart), `crates/dida-cli/tests/cli_integration.rs`
  - Create: `skills/faro-agent/SKILL.md` (remove `skills/dida-agent/SKILL.md`)
- **Desktop Host (`apps/app/src-tauri`)**:
  - Modify: `tauri.conf.json`, `src/desktop_win.rs`, `src/windows.rs`, `src/tray.rs`, `src/reminders.rs`, `src/ipc_server.rs`, `src/commands.rs`, `src/sync_service.rs`, `src/lib.rs`
- **Android FFI & Native (`crates/dida-ffi`, `apps/app/src-tauri/gen/android`)**:
  - Modify: `crates/dida-ffi/src/lib.rs`
  - Create: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/CalendarSyncManager.kt`
  - Modify: `AndroidManifest.xml`, `DidaNativeBridge.kt`, `HyperOsHelper.kt`, `MainActivity.kt`, `AlarmScheduler.kt`, `AlarmReceiver.kt`, `StrongAlarmActivity.kt`, `BootReceiver.kt`, `SyncForegroundService.kt`, `res/layout/activity_strong_alarm.xml`
- **Frontend (`apps/app/src`)**:
  - Create: `src/stores/preferencesStore.ts`, `src/lib/reminderSounds.ts`, `src/components/TaskComposerCard.tsx`, `src/components/__tests__/M7Features.test.tsx`
  - Modify: `src/lib/api.ts`, `src/lib/androidBridge.ts`, `src/stores/appStore.ts`, `src/components/MotionPrimitives.tsx`, `src/App.tsx`, `src/components/DeskCalendarCard.tsx`, `src/components/calendar/CalendarView.tsx`, `src/components/TaskListView.tsx`, `src/components/TaskDetailDrawer.tsx`, `src/widgets/QuickCaptureBar.tsx`, `src/widgets/StrongAlertWindow.tsx`, `src/components/SettingsAppearanceModal.tsx`, `src/components/SettingsDesktopTab.tsx`, `src/components/SettingsBackupTab.tsx`, `src/components/SettingsSyncTab.tsx`, `src/components/SettingsAiMemoryTab.tsx`

---

### Task 1: Core Schema `0007`, Dual-Layer Settings, Reminder Templates, Sync & Settings Undo (`crates/dida-core`)

**Files:**
- Create: `crates/dida-core/src/migrations/0007_m7_task_reminder_message.sql`
- Create: `crates/dida-core/src/settings.rs`
- Modify: `crates/dida-core/src/db.rs`
- Modify: `crates/dida-core/src/models.rs`
- Modify: `crates/dida-core/src/repo/tasks.rs`
- Modify: `crates/dida-core/src/reminders.rs`
- Modify: `crates/dida-core/src/sync/engine.rs`
- Modify: `crates/dida-core/src/sync/pairing.rs`
- Modify: `crates/dida-core/src/io/backup.rs`
- Modify: `crates/dida-core/src/planning/batch.rs`
- Modify: `crates/dida-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `APP_PREFERENCES_META_KEY = "app_preferences"`, `DEVICE_REMINDER_SETTINGS_META_KEY = "device_reminder_settings"`, `DESKTOP_EXE_PATH_META_KEY = "desktop_exe_path"`
  - `DeskCalendarMode` (`Day | Month`), `AnimationLevel` (`Smooth | Vivid | Minimal`), `CalendarDefaultMode` (`Day | Week | Month`), `ReminderSoundPreset` (`ChimeSoft | BellCrisp | Marimba | ZenBowl | AlarmPulse | Custom | Silent`)
  - `AppPreferences` & `DeviceReminderSettings` (with `.normalized() -> Result<Self>`)
  - `SettingsRepo::load_preferences(db)`, `save_preferences(db, &AppPreferences)`, `reset_preferences(db)`
  - `SettingsRepo::load_device_reminder_settings(db)`, `save_device_reminder_settings(db, &DeviceReminderSettings)`, `reset_device_reminder_settings(db)`
  - `SettingsRepo::load_desktop_exe_path(db)`, `save_desktop_exe_path(db, &str)`
  - `SettingsRepo::validate_custom_sound_filename(name: &str) -> Result<String>` (single-segment, extension in `mp3|wav|ogg|m4a|flac`, no `/`, `\`, `..`)
  - `render_reminder_text(prefs: &AppPreferences, ctx: &ReminderTemplateContext) -> (String, String)`
  - `Task.reminder_message`, `CreateTaskInput.reminder_message`, `UpdateTaskInput.reminder_message` (`Option<Option<String>>`)
  - `DueReminder.{reminder_message, list_name, priority, resistance_level, micro_step_0, rendered_title, rendered_body}`
  - `PlanningEngine::record_settings_undo_batch(db, source: &str, summary: &str, before_theme: Option<ThemeConfig>, before_local: Option<LocalAppearanceConfig>, before_prefs: Option<AppPreferences>, before_reminders: Option<DeviceReminderSettings>) -> Result<String>` (restored transparently by existing `PlanningEngine::undo_batch`)

- [ ] **Step 1: Write failing unit tests in `crates/dida-core/src/settings.rs` and `crates/dida-core/src/reminders.rs` and `crates/dida-core/src/sync/engine.rs`**

Pin these exact test assertions:
- `settings::tests::preferences_validation_and_sync_ops`: saving `AppPreferences` emits 1 `sync_ops` row (`entity_type = "app_meta"`, `entity_id = "app_preferences"`), clamps/rejects invalid `default_focus_minutes` (`<5` or `>180`), rejects empty `reminder_snooze_presets`, rejects invalid `default_all_day_reminder_time` (`"25:99"`).
- `settings::tests::device_reminder_settings_never_sync_and_compat_with_legacy_policy`: saving `DeviceReminderSettings` emits `0` `sync_ops` and does not advance HLC; syncs `policy` bidirectionally with `device_reminder_policy`; rejects path-traversal `custom_sound_file` (`"../evil.mp3"`, `"a/b.wav"`, `"bad.exe"`).
- `settings::tests::render_reminder_text_handles_variables_override_and_fallbacks`: verifies `{{任务名}}`, `{{时间}}`, `{{日期}}`, `{{清单}}`, `{{优先级}}`, `{{抗拒度}}`, `{{第0步}}`, `{{自定义语}}`; verifies `task.reminder_message` overrides body even when template omits `{{自定义语}}`; verifies unknown `{{foo}}` is stripped and empty body falls back cleanly to non-empty text.
- `reminders::tests::scheduler_uses_preferences_default_time_escalation_and_renders_copy`: creating all-day task with `default_all_day_reminder_time = "08:30"` fires at `08:30`, snoozing with `reminder_auto_escalate_on_snooze = false` keeps `Soft`, and `DueReminder.rendered_title/rendered_body` match `render_reminder_text`.
- `sync::engine::tests::app_meta_whitelist_allows_app_preferences_and_rejects_device_local_keys`: remote ops for `app_preferences` and `tasks.reminder_message` apply via LWW; remote ops for `device_reminder_settings`, `local_appearance_config`, and `desktop_exe_path` return `OpOutcome::Rejected`.
- `planning::batch::tests::settings_undo_batch_restores_theme_prefs_and_local_settings`: recording a settings undo batch and calling `PlanningEngine::undo_batch` restores prior `ThemeConfig`, `LocalAppearanceConfig`, `AppPreferences`, and `DeviceReminderSettings`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p dida-core --release --offline settings::tests`
Expected: FAIL (module `settings` not yet created / missing fields).

- [ ] **Step 3: Implement Migration `0007`, `settings.rs`, and wire `db.rs`, `models.rs`, `repo/tasks.rs`, `reminders.rs`, `sync/engine.rs`, `io/backup.rs`, `planning/batch.rs`, `lib.rs`**

Key exact rules:
- `0007_m7_task_reminder_message.sql`: `ALTER TABLE tasks ADD COLUMN reminder_message TEXT;`; bump `SCHEMA_VERSION` to `7` in `db.rs`.
- `TaskRepo::create` & `backfill_all_day_reminder_defaults`: load `SettingsRepo::load_preferences(db)?.default_all_day_reminder_time` as default when creating an all-day task reminder with `fixed_time: None` (preserve `09:00` default so all existing tests stay green). Normalize `reminder_message` (trim; empty → `None`; `> 500` chars → `Validation` error).
- `ReminderScheduler`: load `AppPreferences` once per `collect_reminders_in_window`, resolve `effective_fixed_time` fallback from `prefs.default_all_day_reminder_time`, apply `prefs.reminder_auto_escalate_on_snooze`, load list names map, and populate `DueReminder.{reminder_message, list_name, priority, resistance_level, micro_step_0, rendered_title, rendered_body}`.
- `sync/engine.rs`: allow `THEME_CONFIG_META_KEY` and `APP_PREFERENCES_META_KEY` in `app_meta` whitelist; add `reminder_message` `ColSpec` to `TASK_SPEC`.
- `sync/pairing.rs`: emit `faro://pair?v=1&...` as `qr_payload` (updating `pairing.rs` unit test assertion).
- `io/backup.rs`: include `reminder_message` in `TaskRow` and `app_preferences: Option<AppPreferences>` in `BackupPayload` (`#[serde(default)]`).
- `planning/batch.rs`: extend `BatchSnapshot` with optional `settings_before: Option<SettingsBeforeSnap>` (`#[serde(default)]`) so `PlanningEngine::undo_batch` atomically restores settings snapshots (and `TaskRowSnap` includes `#[serde(default)] reminder_message: Option<String>`).

- [ ] **Step 4: Run `dida-core` tests**

Run: `cargo test -p dida-core --release --offline`
Expected: PASS (all existing 120+ tests + all new M7 core tests green).

- [ ] **Step 5: Commit**

```bash
git add crates/dida-core
git commit -m "feat(core): add Migration 0007, typed dual-layer settings, reminder templates & settings undo"
```

---

### Task 2: Full 39-Tool MCP Engine, Security Guards & Host Hooks (`crates/dida-core/src/mcp.rs`)

**Files:**
- Modify: `crates/dida-core/src/mcp.rs`
- Modify: `crates/dida-core/src/lib.rs`

**Interfaces:**
- Consumes: `SettingsRepo`, `AppPreferences`, `DeviceReminderSettings`, `ThemeRepo`, `TaskRepo`, `ListRepo`, `HabitRepo`, `FocusRepo`, `EconomyRepo`, `MemoryRepo`, `PlanningEngine` (Task 1 & existing)
- Produces:
  - `pub trait McpHostOps`:
    - `fn get_autostart(&self) -> Result<bool>`
    - `fn set_autostart(&self, enabled: bool) -> Result<bool>`
    - `fn import_custom_sound_from_path(&self, source_path: &str) -> Result<(String, String)>` (returns `(stored_filename, display_name)`)
  - `pub struct NoopMcpHostOps;`
  - `pub struct McpDispatchOutcome { pub response: Option<Value>, pub mutated: bool, pub appearance_changed: bool, pub reminders_changed: bool }`
  - `pub fn handle_mcp_request_with_meta(db: &DidaDb, scope: McpScope, req: Value, host: &dyn McpHostOps) -> McpDispatchOutcome`
  - Existing `pub fn handle_mcp_request(db: &DidaDb, scope: McpScope, req: Value) -> Option<Value>` preserved as wrapper using `&NoopMcpHostOps`.
  - `serverInfo.name = "faro-mcp"`.

- [ ] **Step 1: Write failing MCP tests in `crates/dida-core/src/mcp.rs`**

Pin these exact tests:
- `mcp_tools_list_exposes_exact_39_tools_and_enforces_read_scope`: asserts `tools.len() == 39` (13 Read + 26 ReadWrite), every Read tool succeeds under `McpScope::Read`, every ReadWrite tool returns `-32003` under `McpScope::Read`, and `initialize` returns `serverInfo.name == "faro-mcp"`.
- `mcp_settings_full_lifecycle_undo_and_meta_flags`: calls `get_settings`, `update_settings` (partial patch across `theme`, `local_appearance`, `preferences`, `reminder_settings`, `autostart` with mock `McpHostOps`), verifies `outcome.mutated == true`, `outcome.appearance_changed == true`, `outcome.reminders_changed == true`, calls `undo_batch` with returned `batch_id` and verifies all settings revert, then tests `reset_settings`.
- `mcp_settings_security_boundary_blocks_secrets_and_ai_provider_writes`: verifies `get_settings` returns only masked `ai_provider_public` (`has_api_key`, never raw key) and zero tokens/passwords/recovery code; verifies `update_settings` / `reset_settings` rejects `ai_provider`, `mcp_access_config`, `sync_vault_key`, `sync_webdav_config`, and path-traversal `custom_sound_file`.
- `mcp_full_entity_crud_tasks_lists_habits_wishes_memories_calendar`: exercises `create_task` (with `reminders`, `reminder_message`, `subtasks`), `get_task`, `update_task`, `delete_task`, `restore_task`, `list_lists`/`create_list`/`update_list`/`delete_list`, `list_habits`/`create_habit`/`update_habit`/`archive_habit`/`checkin_habit`, `create_wish`/`update_wish`/`delete_wish`, `update_memory`/`delete_memory`, `get_calendar_range`, `find_free_slots`, `batch_plan`, `get_focus_stats`, `list_undo_history`.

- [ ] **Step 2: Run MCP tests to verify failure**

Run: `cargo test -p dida-core --release --offline mcp::tests`
Expected: FAIL (only 12 tools, missing `handle_mcp_request_with_meta`).

- [ ] **Step 3: Implement all 39 MCP tools and `handle_mcp_request_with_meta` in `crates/dida-core/src/mcp.rs`**

Exact 39-tool roster:
- **Read (13)**: `get_settings`, `list_tasks`, `get_task`, `get_calendar_range`, `find_free_slots`, `list_lists`, `list_habits`, `get_focus_stats`, `get_wish_summary`, `get_focus_brief`, `list_memories`, `list_brain_dumps`, `list_undo_history`.
- **ReadWrite (26)**: `update_settings`, `reset_settings`, `create_task`, `update_task`, `delete_task`, `restore_task`, `complete_task`, `diagnose_task`, `attach_prep_draft`, `batch_plan`, `create_list`, `update_list`, `delete_list`, `create_habit`, `update_habit`, `archive_habit`, `checkin_habit`, `create_wish`, `update_wish`, `delete_wish`, `redeem_wish`, `upsert_memory`, `update_memory`, `delete_memory`, `ingest_brain_dump`, `undo_batch`.
- Partial settings merge: serialize current struct to `Value`, recursively merge JSON object patch (for `theme`, `local_appearance`, `preferences`, `reminder_settings`), deserialize back, call `.normalized()?`, record `PlanningEngine::record_settings_undo_batch(...)` before saving. Reject unknown top-level keys (including `ai_provider`, `sync_vault_key`, `mcp_access_config`, `sync_webdav_config`).

- [ ] **Step 4: Run `dida-core` tests**

Run: `cargo test -p dida-core --release --offline`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/dida-core/src/mcp.rs crates/dida-core/src/lib.rs
git commit -m "feat(mcp): expand Faro MCP server to 39 full-control tools with security guards and meta flags"
```

---

### Task 3: IPC Protocol, `faro` CLI Full Commands, stdio MCP Host Proxy & `skills/faro-agent` (`crates/dida-core`, `crates/dida-cli`, `skills/`)

**Files:**
- Modify: `crates/dida-core/src/ipc_protocol.rs`
- Modify: `crates/dida-cli/Cargo.toml`
- Modify: `crates/dida-cli/src/commands.rs`
- Modify: `crates/dida-cli/src/ipc_client.rs`
- Modify: `crates/dida-cli/src/lib.rs`
- Modify: `crates/dida-cli/src/output.rs`
- Modify: `crates/dida-cli/tests/cli_integration.rs`
- Create: `skills/faro-agent/SKILL.md`
- Delete: `skills/dida-agent/SKILL.md`

**Interfaces:**
- Consumes: `SettingsRepo`, `handle_mcp_request_with_meta`, `McpHostOps` (Tasks 1–2)
- Produces:
  - New `IpcCommand` variants: `SettingsGet { sections }`, `SettingsUpdate { patch }`, `SettingsReset { section }`, `ListsList`, `ListCreate`, `ListUpdate`, `ListDelete`, `HabitsList { date, include_archived }`, `HabitCreate`, `HabitUpdate`, `HabitArchive`, `HabitCheckin`, `TaskRestore { id }`
  - `ipc_client::forward_mcp_via_ipc(db_override, req: &Value) -> Option<Option<Value>>` (forwards stdio MCP to live host `POST /mcp` when `ipc.json` is healthy and `--db` is not isolated)
  - Non-breaking CLI commands: `faro settings get|set|reset`, `faro lists ls|add|update|delete`, `faro habits status|ls|add|update|archive|checkin` (alias `habit`), `faro add/update --reminder-message`, `faro task restore <ID>`
  - Standalone Windows `CliMcpHostOps` resolving `desktop_exe_path` (or sibling `FaroApp.exe`) for HKCU `Run\Faro` autostart and `<app_data_dir>/sounds/` audio import.

- [ ] **Step 1: Write failing CLI integration tests in `crates/dida-cli/tests/cli_integration.rs`**

Pin these tests:
- `cli_settings_get_set_reset_and_lists_habits_task_restore`: runs `faro` binary against temp `--db` for `settings get --json`, `settings set --calendar-mode month --animation-level vivid --json`, `settings reset --section preferences --json`, `lists add/ls/update/delete --json`, `habits add/ls/checkin/archive --json`, `add "喝水" --reminder-message "立刻喝一杯温水" --json`, `delete` + `task restore --json`.
- `cli_mcp_stdio_exposes_39_tools_and_faro_mcp_server_name`: pipes `initialize` and `tools/list` JSON-RPC lines to `faro --db <tmp> mcp` and verifies `serverInfo.name == "faro-mcp"` and `39` tools.
- `cli_mcp_stdio_proxies_to_live_ipc_server`: starts mock loopback HTTP server mimicking `/health` + `/mcp`, points `DIDA_IPC_FILE` to it, pipes JSON-RPC into `faro mcp`, and asserts the request hit `POST /mcp` with Bearer token and returned the proxied response.

- [ ] **Step 2: Run CLI tests to verify failure**

Run: `cargo test -p dida-cli --release --offline`
Expected: FAIL (new subcommands and stdio proxy not yet implemented).

- [ ] **Step 3: Implement IPC commands, CLI subcommands, stdio MCP host proxy, standalone `CliMcpHostOps`, and `skills/faro-agent/SKILL.md`**

Key constraints:
- Keep existing `faro list` (task listing), `faro add`, `faro update`, `faro habits status` 100% backward-compatible.
- In `ipc_client.rs`, add `forward_mcp_via_ipc`: if `db_override.is_some()` and `DIDA_IPC_FILE` is unset, skip IPC (matching `execute_command` isolation rule); otherwise probe `ipc.json` (health check accepts `"app": "faro"` or legacy `"didalike"`), POST to `http://127.0.0.1:<port>/mcp` with `Authorization: Bearer <token>`, handle `200` (return `Some(Some(json))`) and `202` (notification → `Some(None)`), fall back to `None` on connection refusal.
- Add `windows-sys` (`Win32_Foundation`, `Win32_System_Registry`) under `[target.'cfg(target_os = "windows")'.dependencies]` in `crates/dida-cli/Cargo.toml` for `CliMcpHostOps` autostart using `desktop_exe_path` or sibling `FaroApp.exe` (never registering `faro.exe`).
- Create `skills/faro-agent/SKILL.md` with full 39-tool MCP reference, settings JSON schema keys, and `faro` CLI reference; remove legacy `skills/dida-agent/SKILL.md`.

- [ ] **Step 4: Run `dida-core` and `dida-cli` tests**

Run: `cargo test -p dida-core --release --offline && cargo test -p dida-cli --release --offline`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/dida-core/src/ipc_protocol.rs crates/dida-cli skills/
git commit -m "feat(cli,skill): add full faro settings/lists/habits CLI, stdio MCP host proxy & faro-agent skill"
```

---

### Task 4: Desktop Host — Bottom-Right Non-Focus Alert, Sound Storage, Independent Toast Routing, MCP Hot-Reload & Faro Branding (`apps/app/src-tauri`)

**Files:**
- Modify: `apps/app/src-tauri/tauri.conf.json`
- Modify: `apps/app/src-tauri/src/desktop_win.rs`
- Modify: `apps/app/src-tauri/src/windows.rs`
- Modify: `apps/app/src-tauri/src/tray.rs`
- Modify: `apps/app/src-tauri/src/reminders.rs`
- Modify: `apps/app/src-tauri/src/ipc_server.rs`
- Modify: `apps/app/src-tauri/src/commands.rs`
- Modify: `apps/app/src-tauri/src/sync_service.rs`
- Modify: `apps/app/src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `SettingsRepo`, `AppPreferences`, `DeviceReminderSettings`, `handle_mcp_request_with_meta`, `McpHostOps` (Tasks 1–2)
- Produces:
  - Tauri commands:
    - `app_preferences_get() -> Result<AppPreferences, String>`
    - `app_preferences_save(prefs: AppPreferences) -> Result<AppPreferences, String>`
    - `app_preferences_reset() -> Result<AppPreferences, String>`
    - `device_reminder_settings_get() -> Result<DeviceReminderSettings, String>`
    - `device_reminder_settings_save(settings: DeviceReminderSettings) -> Result<DeviceReminderSettings, String>`
    - `device_reminder_settings_reset() -> Result<DeviceReminderSettings, String>`
    - `reminder_sound_import(filename: String, bytes_base64: String) -> Result<DeviceReminderSettings, String>`
    - `reminder_sound_read_data_url() -> Result<Option<String>, String>`
    - `reminder_sound_clear() -> Result<DeviceReminderSettings, String>`
  - `desktop_win::compute_bottom_right_position(work_left, work_top, work_right, work_bottom, win_w, win_h, margin) -> (i32, i32)`
  - `desktop_win::position_and_show_alert_window(win: &WebviewWindow, width_logical: u32, height_logical: u32, steal_focus: bool)`
  - `reminders::resolve_windows_dispatch(settings: &DeviceReminderSettings, due: &DueReminder) -> WindowsReminderDispatch { show_toast: bool, show_popup: bool, effective_due: DueReminder }`
  - `ipc_server::IpcMutationSignals { data_changed, appearance_changed, reminders_changed }` callback

- [ ] **Step 1: Write failing desktop unit tests in `desktop_win.rs`, `reminders.rs`, `windows.rs`, `ipc_server.rs`, `commands.rs`**

Pin these tests:
- `desktop_win::tests::compute_bottom_right_position_respects_work_area_and_clamps`: tests standard `1920x1040` work area, top/left taskbar offset, and tiny monitor clamping.
- `reminders::tests::resolve_windows_dispatch_honors_independent_toast_and_popup_switches`: tests soft vs strong with all combinations of `windows_popup_enabled`, `windows_popup_for_soft/strong`, `windows_system_toast_enabled`, `windows_system_toast_for_soft/strong`, `SoftOnly`, and `Silent`.
- `windows::tests::widget_descriptors_use_faro_branding_and_bottom_right_alert_dimensions`: verifies `"Faro · 番茄胶囊"`, `"Faro · 快速添加"`, `"Faro · 日程提醒"`, and alert size `400 × 310`.
- `commands::tests::sound_import_validates_extension_size_and_roundtrips_data_url`: verifies `.mp3`/`.wav` import writes under `sounds/`, rejects `.exe` / `> 5 MB` / path traversal, returns `data:audio/mpeg;base64,...`, and clears cleanly.
- `ipc_server::tests::mcp_local_setting_mutation_triggers_hot_reload_even_with_zero_sync_ops`: calls `POST /mcp` with `update_settings` modifying `local_appearance.sidebar_mode` and `reminder_settings.windows_system_toast_enabled`, asserts `sync_ops` count stayed `0` AND `on_mutated` fired with `appearance_changed == true, reminders_changed == true`.

- [ ] **Step 2: Run desktop tests to verify failure**

Run: `cargo test -p dida-app --release --features custom-protocol --offline`
Expected: FAIL.

- [ ] **Step 3: Implement Windows bottom-right no-activate alert, sound storage, Toast routing, MCP hot-reload, CSP, and Faro branding**

Key exact details:
- `tauri.conf.json`: add `media-src 'self' data: blob:` to CSP.
- `desktop_win.rs`:
  - `SystemParametersInfoW(SPI_GETWORKAREA, ...)` + DPI scale factor for bottom-right coordinates.
  - `position_and_show_alert_window`: when `!steal_focus`, apply `WS_EX_NOACTIVATE` via `GetWindowLongPtrW`/`SetWindowLongPtrW(GWL_EXSTYLE)` and position/show with `SetWindowPos(hwnd, HWND_TOPMOST, x, y, phys_w, phys_h, SWP_NOACTIVATE | SWP_SHOWWINDOW)` (no `.center()`, no `.set_focus()`!).
  - `set_autostart`: write `"Faro"` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` and delete legacy `"DidaLike"` value; `autostart_is_enabled` checks `"Faro"` OR legacy `"DidaLike"`.
  - On desktop startup in `lib.rs`, persist `std::env::current_exe()` via `SettingsRepo::save_desktop_exe_path(&db, ...)` so standalone `faro.exe` always resolves `FaroApp.exe`.
- `windows.rs`: alert descriptor uses `400 × 310` and `"Faro · 日程提醒"`; `open_reminder_alert` reads `DeviceReminderSettings` and calls `desktop_win::position_and_show_alert_window(&win, 400, 310, settings.windows_popup_steal_focus)` (and reuses open window without stealing focus when already visible).
- `reminders.rs`: route via `resolve_windows_dispatch`, pass `effective_due.rendered_title` & `effective_due.rendered_body` to `desktop_win::show_windows_toast`, and update `trigger_test_reminder` to render via `render_reminder_text` with Faro copy.
- `tray.rs`, `sync_service.rs`, `commands.rs`: replace `"退出 DidaLike"` → `"退出 Faro · 澄屿"`, `.tooltip("DidaLike")` → `"Faro · 澄屿"`, `"DidaLike Desktop"` → `"Faro Desktop"`, `"DidaLike Client"` → `"Faro Client"`; update `reminder_start_icebreaker` to read `app_preferences.default_icebreaker_minutes` (instead of hardcoded 5) and `reminder_start_focus` to default to `app_preferences.default_focus_minutes` when minutes is omitted/0.
- `ipc_server.rs`: return `{"ok":true,"app":"faro"}` on `/health`, wire `DesktopMcpHostOps` into `handle_mcp_request_with_meta`; on `mutated`, emit `dida://data-changed`, on `appearance_changed` emit `dida://widget-style-changed` + re-apply main window backdrop, on `reminders_changed` call `reminders::notify_worker`. Also in `lib.rs` register all 9 new Tauri commands in `generate_handler!`.

- [ ] **Step 4: Run `dida-app` tests**

Run: `cargo test -p dida-app --release --features custom-protocol --offline`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/app/src-tauri
git commit -m "feat(desktop): bottom-right no-focus alert, custom audio store, Toast switches, MCP hot-reload & Faro branding"
```

---

### Task 5: Android FFI Extensions & HyperOS 4 Native `CalendarContract` Sync + Dynamic `StrongAlarmActivity`

**Files:**
- Modify: `crates/dida-ffi/src/lib.rs`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/AndroidManifest.xml`
- Create: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/CalendarSyncManager.kt`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/DidaNativeBridge.kt`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/HyperOsHelper.kt`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/MainActivity.kt`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/AlarmScheduler.kt`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/AlarmReceiver.kt`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/StrongAlarmActivity.kt`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/BootReceiver.kt`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/SyncForegroundService.kt`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/res/layout/activity_strong_alarm.xml`

**Interfaces:**
- Consumes: `SettingsRepo`, `AppPreferences`, `DeviceReminderSettings`, `ReminderScheduler` (Task 1)
- Produces:
  - 2 new JNI exports in `crates/dida-ffi/src/lib.rs` (total **22** JNI exports):
    - `Java_com_didalike_app_DidaNativeBridge_nativeGetDeviceReminderSettingsJson(dbPath)`
    - `Java_com_didalike_app_DidaNativeBridge_nativeListCalendarSyncEventsJson(dbPath, horizonDays, tz)`
  - Extended `nativeListUpcomingReminders` JSON payload adding: `android_local_alarm_enabled`, `snooze_presets`, `auto_escalate_on_snooze`, `default_focus_minutes`, `default_icebreaker_minutes`, `strong_sound_preset`, `custom_sound_file`, `sound_volume`, plus `rendered_title` / `rendered_body` on each reminder.
  - `CalendarSyncManager.syncNow(context: Context)` & `CalendarSyncManager.listWritableCalendarsJson(context: Context): String`
  - `AndroidHyperOsJsBridge` new JS methods: `requestCalendarPermissions(): Boolean`, `listWritableCalendars(): String`, `triggerCalendarSync(): Boolean` (and `getPermissionStatus()` gains `calendarGranted: Boolean`).

- [ ] **Step 1: Write failing FFI tests in `crates/dida-ffi/src/lib.rs`**

Pin these tests:
- `ffi_device_reminder_settings_and_upcoming_metadata_roundtrip`: verifies `get_device_reminder_settings_json` returns `android_local_alarm_enabled` & `android_calendar_sync_*`, and `list_upcoming_reminders` returns `rendered_title`, `rendered_body`, `snooze_presets`, `auto_escalate_on_snooze`, `default_focus_minutes`, `default_icebreaker_minutes`.
- `ffi_list_calendar_sync_events_projects_dated_tasks_with_reminder_offsets_and_respects_all_day_flag`: creates timed task with `-15m` reminder, timed task without reminders, all-day task, and completed task; verifies completed task excluded, task with reminder gets `[15]`, task without reminder gets `[android_calendar_reminder_minutes]`, and toggling `android_calendar_sync_all_day = false` omits the all-day task.

- [ ] **Step 2: Run `dida-ffi` tests to verify failure**

Run: `cargo test -p dida-ffi --release --offline`
Expected: FAIL.

- [ ] **Step 3: Implement `crates/dida-ffi` extensions and Android Kotlin/XML changes**

Key exact details:
- `dida-ffi`: add `api::get_device_reminder_settings_json` & `api::list_calendar_sync_events_json` + their two `#[no_mangle]` JNI wrappers (total 22 JNI exports); update `start_focus_from_reminder` & `start_icebreaker_5m` to use `app_preferences.default_focus_minutes` / `default_icebreaker_minutes`.
- `AndroidManifest.xml`: add `READ_CALENDAR` and `WRITE_CALENDAR`.
- `CalendarSyncManager.kt`:
  - Checks `READ_CALENDAR` + `WRITE_CALENDAR` before touching `ContentResolver` (catches `SecurityException` gracefully without crashing).
  - Resolves target calendar ID (`androidCalendarId` if writable, else primary visible writable calendar).
  - If `!androidCalendarSyncEnabled`: deletes ONLY events where `CUSTOM_APP_PACKAGE = context.packageName` and clears `SharedPreferences("faro_calendar_sync")`.
  - If enabled: diffs `listCalendarSyncEvents` against stored `occKey -> (eventId, contentHash)` map + `CUSTOM_APP_PACKAGE` query; upserts `CalendarContract.Events` (`CUSTOM_APP_PACKAGE`, `CUSTOM_APP_URI = "faro://occ/<occKey>"`, `TITLE`, `DESCRIPTION`, `DTSTART`, `DTEND`, `ALL_DAY`, `EVENT_TIMEZONE`) and replaces `CalendarContract.Reminders` per `reminderOffsetsMinutes`; deletes stale Faro-owned events only.
- `AlarmScheduler.kt` & `AlarmReceiver.kt`:
  - Skip scheduling / cancel all local alarms if `policy == "silent"` OR `!androidLocalAlarmEnabled`.
  - Pass `rendered_title`, `rendered_body`, `snooze_presets` (`IntArray`), `auto_escalate_on_snooze`, `default_focus_minutes`, `default_icebreaker_minutes`, `strong_sound_preset`, `custom_sound_file`, `sound_volume` in Intent extras.
  - Notification uses `renderedTitle`, `renderedBody`, first snooze preset minute, and dynamic escalation copy.
- `StrongAlarmActivity.kt` & `activity_strong_alarm.xml`:
  - Dynamically inflate/create 1–6 snooze buttons in a horizontal/wrapped container from `snooze_presets`.
  - Add「先试 N 分钟破冰」button calling `DidaNativeBridge.startIcebreaker5m(...)` and opening `MainActivity` (`pomodoro`).
  - Audio playback: if `isStrong` and `strongSoundPreset == "silent"`, silence audio (vibrate only); if `strongSoundPreset == "custom"` and `<dataDir>/sounds/<customSoundFile>` exists, play looping `MediaPlayer` with `USAGE_ALARM` and `setVolume(vol, vol)`; else fall back to `RingtoneManager.TYPE_ALARM`.
- Hook `CalendarSyncManager.syncNow(appCtx)` in `MainActivity.onResume`, `AndroidHyperOsJsBridge.rescheduleAlarms` & `triggerCalendarSync`, `BootReceiver`, and `SyncForegroundService` after sync pulls.

- [ ] **Step 4: Run `dida-ffi` unit tests**

Run: `cargo test -p dida-ffi --release --offline`
Expected: PASS (full Android Gradle build & 22-JNI verification runs in Task 10).

- [ ] **Step 5: Commit**

```bash
git add crates/dida-ffi apps/app/src-tauri/gen/android
git commit -m "feat(android,ffi): add CalendarContract sync, dual alarm switches, custom audio & dynamic StrongAlarmActivity"
```

---

### Task 6: Frontend API Layer, Preferences Store, Sound Engine & Fluid Motion System (`apps/app/src`)

**Files:**
- Create: `apps/app/src/stores/preferencesStore.ts`
- Create: `apps/app/src/lib/reminderSounds.ts`
- Modify: `apps/app/src/lib/api.ts`
- Modify: `apps/app/src/lib/androidBridge.ts`
- Modify: `apps/app/src/components/MotionPrimitives.tsx`
- Modify: `apps/app/src/App.tsx`

**Interfaces:**
- Consumes: Task 4 Tauri commands (`app_preferences_*`, `device_reminder_settings_*`, `reminder_sound_*`) & Task 5 Android bridge methods (`requestCalendarPermissions`, `listWritableCalendars`, `triggerCalendarSync`)
- Produces:
  - `usePreferencesStore`: `{ preferences: AppPreferences, reminderSettings: DeviceReminderSettings, loaded: boolean, loadAll(), updatePreferences(patch), resetPreferences(), updateReminderSettings(patch), resetReminderSettings(), importCustomSound(filename, base64), clearCustomSound() }`
  - `playReminderSound(preset: ReminderSoundPreset, volume: number, customDataUrl?: string | null): () => void` (returns stop handle; supports all 5 Web Audio synth presets + HTML5 `Audio` custom file + `silent`)
  - `resolveMotionProfile(level: AnimationLevel, reducedMotion: boolean)`
  - Upgraded `DeskCalendarFlip` (accepting `variant?: "day" | "month"` + `animationLevel?: AnimationLevel`)
  - Direction-aware `<AnimatePresence mode="wait" custom={navDirection}>` view transition in `App.tsx`

- [ ] **Step 1: Write failing frontend tests in `apps/app/src/components/__tests__/M7Features.test.tsx` (Part 1: Store, Sounds & Motion)**

Pin these tests:
- `preferencesStore loads, patches, resets, and syncs live on data-changed`
- `reminderSounds plays all 5 presets without throwing, respects silent, and plays custom Audio data URL with clamped volume`
- `App view transitions compute nav direction cleanly and respect minimal animation_level`

- [ ] **Step 2: Run Vitest on `M7Features.test.tsx` to verify failure**

Run: `npx vitest run src/components/__tests__/M7Features.test.tsx` (in `apps/app`)
Expected: FAIL.

- [ ] **Step 3: Implement `api.ts`, `androidBridge.ts`, `preferencesStore.ts`, `reminderSounds.ts`, `MotionPrimitives.tsx`, and `App.tsx`**

Key exact details:
- `api.ts`: add TypeScript types (`AppPreferences`, `DeviceReminderSettings`, `DeskCalendarMode`, `AnimationLevel`, `ReminderSoundPreset`, `DueReminder` extended fields, `Task.reminder_message`) and invoke wrappers + browser-preview localStorage fallbacks so tests and web preview work seamlessly.
- `androidBridge.ts`: add `calendarGranted` to `HyperOsPermissionStatus`, `"calendar"` to `HyperOsSettingKind`, plus `requestAndroidCalendarPermissions()`, `listAndroidWritableCalendars()`, `triggerAndroidCalendarSync()`.
- `reminderSounds.ts`: pure Web Audio API synthesis for `chime_soft`, `bell_crisp`, `marimba`, `zen_bowl`, `alarm_pulse` with clean node teardown; `HTMLAudioElement` for `custom` data URL with volume clamping `0..1`.
- `MotionPrimitives.tsx`: `resolveMotionProfile(level, reducedMotion)` returning tuned transitions for `smooth` / `vivid` / `minimal`; upgrade `DeskCalendarFlip` with `variant="day"` (3D top-hinge fold ±16° / ±28° + transient CSS shadow gradient overlay) and `variant="month"` (horizontal card-deck glide ±28px + depth scale `0.975`), zero idle GPU.
- `App.tsx`: load `usePreferencesStore.getState().loadAll()` on mount and on `dida://data-changed` / `dida://widget-style-changed`; compute `navDirection` from deterministic route index (`tasks=0, calendar=1, eisenhower=2, pomodoro=3, wishes=4, completed=5, trash=6`); wrap `renderActiveView()` in `<AnimatePresence mode="wait" initial={false} custom={navDirection}>` with GPU-only `transform` + `opacity` transitions scaled by `animation_level`. Also call `triggerAndroidCalendarSync()` alongside `rescheduleAndroidAlarms()` on Android `dida://data-changed`.

- [ ] **Step 4: Run frontend checks**

Run: `npx tsc --noEmit && npx vitest run src/components/__tests__/M7Features.test.tsx` (in `apps/app`)
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/app/src/lib/api.ts apps/app/src/lib/androidBridge.ts apps/app/src/lib/reminderSounds.ts apps/app/src/stores/preferencesStore.ts apps/app/src/components/MotionPrimitives.tsx apps/app/src/App.tsx apps/app/src/components/__tests__/M7Features.test.tsx
git commit -m "feat(ui): add preferencesStore, 5-preset/custom sound engine & direction-aware fluid motion"
```

---

### Task 7: Home Dual-Mode Calendar Card (`大数字 ↔ 小数字`) & Calendar Day-View Jump + Timeblock Popover

**Files:**
- Modify: `apps/app/src/stores/appStore.ts`
- Modify: `apps/app/src/components/DeskCalendarCard.tsx`
- Modify: `apps/app/src/components/TaskListView.tsx` (pass `onOpenCalendar(date, mode)` to `DeskCalendarCard`)
- Modify: `apps/app/src/components/calendar/CalendarView.tsx`
- Modify: `apps/app/src/components/__tests__/M7Features.test.tsx`

**Interfaces:**
- Consumes: `usePreferencesStore` (`desk_calendar_mode`, `animation_level`, `calendar_default_mode`, `calendar_show_lunar`), upgraded `DeskCalendarFlip` (Task 6)
- Produces:
  - `ActiveView` calendar variant: `{ key: "calendar"; initialDate?: string; initialMode?: CalendarMode }`
  - `DeskCalendarCardProps.onOpenCalendar?: (dateStr: string, mode?: CalendarMode) => void`

- [ ] **Step 1: Add failing tests in `M7Features.test.tsx` (Part 2: Dual Calendar & Day Jump)**

Pin these tests:
- `DeskCalendarCard toggles between large-number day mode and small-number month mode and persists preference`
- `DeskCalendarCard in small-number month mode renders full month grid with task dots and clicking a day jumps to Calendar day view for that exact date`
- `CalendarView switches immediately to day mode and target date when initialMode="day" and initialDate are supplied`
- `CalendarView timeblock drag opens anchored creation popover instead of silently saving 新时间块`

- [ ] **Step 2: Run Vitest to verify failure**

Run: `npx vitest run src/components/__tests__/M7Features.test.tsx` (in `apps/app`)
Expected: FAIL.

- [ ] **Step 3: Implement dual-mode `DeskCalendarCard.tsx`, `appStore.ts`, and `CalendarView.tsx` updates**

Key exact details:
- `DeskCalendarCard.tsx`:
  - Top bar includes liquid segmented pill `大数字` / `小数字`, synced with `usePreferencesStore((s) => s.preferences.desk_calendar_mode)` and calling `updatePreferences({ desk_calendar_mode })`.
  - **大数字 mode**: single-day sheet with large tabular day number, month + weekday, lunar caption, prev/next day flip (`DeskCalendarFlip variant="day"`), keyboard `ArrowLeft`/`ArrowRight` when focused, completion progress ring, and「查看日程」button calling `onOpenCalendar(viewDate, "day")`.
  - **小数字 mode**: monthly header (`YYYY年M月` + prev/next month arrows +「回今天」), 7-column Mon–Sun compact grid (`getMonthGridDates`), fetches month task counts via `api.calendarRange(firstDate, lastDate, timezone)` (keyed by month + `dataVersion`), renders 1–3 task indicator dots + today highlight + lunar micro-label when `calendar_show_lunar` is enabled, uses `DeskCalendarFlip variant="month"` when flipping months, and clicking any day calls `onOpenCalendar(dateStr, "day")`.
  - Smooth height/opacity morph (`AnimatePresence mode="wait"`) between day & month modes.
- `CalendarView.tsx`:
  - Sync `mode` & `anchorDate` whenever `initialMode` or `initialDate` prop changes (and default to `app_preferences.calendar_default_mode` / `calendar_show_lunar` when unspecified).
  - Replace silent `"新时间块"` auto-creation in `handleCreateTimeblock` with an inline glass popover prefilled with the dragged time range, title input (`autoFocus`), priority & reminder toggle chips, Enter to create, Esc to cancel.

- [ ] **Step 4: Run tests**

Run: `npx tsc --noEmit && npx vitest run src/components/__tests__/M7Features.test.tsx src/components/__tests__/CloudyDesignAndResponsive.test.tsx src/components/calendar/__tests__/CalendarView.test.tsx` (in `apps/app`)
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/app/src/stores/appStore.ts apps/app/src/components/DeskCalendarCard.tsx apps/app/src/components/TaskListView.tsx apps/app/src/components/calendar/CalendarView.tsx apps/app/src/components/__tests__/M7Features.test.tsx
git commit -m "feat(calendar): dual-mode Home calendar (day/month flip) with direct day-view jump & timeblock popover"
```

---

### Task 8: Progressive Full-Detail Task Creation (`TaskComposerCard`), Detail Parity & Interactive `QuickCaptureBar`

**Files:**
- Create: `apps/app/src/components/TaskComposerCard.tsx`
- Modify: `apps/app/src/components/TaskListView.tsx`
- Modify: `apps/app/src/components/TaskDetailDrawer.tsx`
- Modify: `apps/app/src/widgets/QuickCaptureBar.tsx`
- Modify: `apps/app/src/components/__tests__/M7Features.test.tsx`

**Interfaces:**
- Consumes: `usePreferencesStore` (default priority, resistance, reminder mode, list ID), `api.quickCaptureParse`, `api.taskCreate`, `PriorityPicker`, `CustomRecurrencePicker`, `SmoothCollapse`
- Produces:
  - `TaskComposerCard({ activeView, lists, tags, todayDate, timezone, onCreated })`

- [ ] **Step 1: Add failing tests in `M7Features.test.tsx` (Part 3: Progressive Task Composer & QuickCapture)**

Pin these tests:
- `TaskComposerCard creates a task with date, time, reminders, recurrence, priority, resistance_level, reminder_message, micro_step_0, notes_md, tags, and initial subtasks in one flow`
- `TaskComposerCard manualDirty guard prevents late debounced NLP response from clobbering manually picked date or priority` (Review Focus #4!)
- `TaskDetailDrawer edits and saves reminder_message`
- `QuickCaptureBar lets user click parsed chips to cycle priority, toggle reminder, and pick list before submitting`

- [ ] **Step 2: Run Vitest to verify failure**

Run: `npx vitest run src/components/__tests__/M7Features.test.tsx` (in `apps/app`)
Expected: FAIL.

- [ ] **Step 3: Implement `TaskComposerCard.tsx` and update `TaskListView.tsx`, `TaskDetailDrawer.tsx`, `QuickCaptureBar.tsx`**

Key exact details:
- `TaskComposerCard.tsx`:
  - Preserves `data-testid="quick-add-input"` on the title input so all existing tests & Android `quick_add` deep link continue to work seamlessly.
  - Row 1: Title input + live 150ms debounced `api.quickCaptureParse` + live NLP badge hints + Submit button.
  - Row 2 (compact chip toolbar): Date/Time popover (今天/明天/后天/下周一/自定义日期 + 全天开关 + 开始/结束时间), Reminder popover (无/准时/提前 5·10·15·30·60m/固定时刻 + 轻/强/常驻 + 多节点添加), Recurrence trigger (`CustomRecurrencePicker`), List selector, `PriorityPicker`, Resistance (`L1/L2/L3`) pill, Tag quick picker, and「更多细节」toggle.
  - Track `manualDirty` set (`date`, `time`, `priority`, `tags`, `list`); only auto-fill non-dirty fields from NLP.
  - Row 3 (`SmoothCollapse` when「更多细节」is open): `reminder_message` input, `micro_step_0` input, `notes_md` textarea, and inline subtask draft list (Enter appends draft item, × removes; on parent submit, creates parent task then creates each subtask with `parent_task_id` and `list_id`).
  - Defaults initialized from `usePreferencesStore.preferences` (`default_task_priority`, `default_task_resistance`, `default_task_list_id`, `default_task_reminder_mode`).
- `TaskDetailDrawer.tsx`: add「专属提醒语」input bound to `reminder_message` with auto-save alongside reminders.
- `QuickCaptureBar.tsx`: make bottom chips interactive (click priority chip to cycle `none → low → medium → high`, click/add reminder toggle `无提醒 / 轻提醒 / 强提醒`, optional list dropdown) and submit via `api.taskCreate` with full merged fields when overrides exist (or `quickCaptureSubmit` when unmodified).

- [ ] **Step 4: Run tests**

Run: `npx tsc --noEmit && npx vitest run src/components/__tests__/M7Features.test.tsx src/components/__tests__/TaskViews.test.tsx src/widgets/__tests__/Widgets.test.tsx` (in `apps/app`)
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/app/src/components/TaskComposerCard.tsx apps/app/src/components/TaskListView.tsx apps/app/src/components/TaskDetailDrawer.tsx apps/app/src/widgets/QuickCaptureBar.tsx apps/app/src/components/__tests__/M7Features.test.tsx
git commit -m "feat(tasks): progressive full-detail TaskComposerCard, reminder_message parity & interactive QuickCapture"
```

---

### Task 9: Bottom-Right Alert Window, Full Personalization Settings UI & Frontend Faro Branding Cleanup

**Files:**
- Modify: `apps/app/src/widgets/StrongAlertWindow.tsx`
- Modify: `apps/app/src/components/SettingsAppearanceModal.tsx`
- Modify: `apps/app/src/components/SettingsDesktopTab.tsx`
- Modify: `apps/app/src/components/SettingsBackupTab.tsx`
- Modify: `apps/app/src/components/SettingsSyncTab.tsx`
- Modify: `apps/app/src/components/SettingsAiMemoryTab.tsx`
- Modify: `apps/app/src/components/__tests__/M7Features.test.tsx`
- Modify: `apps/app/src/widgets/__tests__/Widgets.test.tsx`
- Modify: `apps/app/src/components/__tests__/HabitsAndPomodoro.test.tsx`
- Modify: `apps/app/src/components/__tests__/SettingsSyncTab.test.tsx`

**Interfaces:**
- Consumes: `usePreferencesStore`, `playReminderSound`, `api.reminderSoundImport/ReadDataUrl/Clear`, `androidBridge` calendar methods (Tasks 4–6)
- Produces: Complete user controls for every M7 setting + Faro-branded UI copy.

- [ ] **Step 1: Add failing tests in `M7Features.test.tsx` & `Widgets.test.tsx`**

Pin these tests:
- `StrongAlertWindow renders custom rendered_title/rendered_body, dynamic snooze presets, default focus/icebreaker minutes, soft auto-close countdown (pauses on mouseEnter), and plays configured sound preset`
- `SettingsAppearanceModal exposes animation_level (smooth/vivid/minimal) and desk_calendar_mode (day/month) controls`
- `SettingsDesktopTab exposes Windows popup/Toast switches, no-focus-steal, soft auto-close, sound preset + local audio upload + volume + preview, reminder template editor with live preview, snooze/focus/task defaults, and on Android exposes dual local-alarm / system-calendar switches + calendar account picker`
- `SettingsBackupTab exports faro-backup-YYYY-MM-DD.json and SettingsSyncTab parses both faro://pair and legacy didalike://pair`

- [ ] **Step 2: Run Vitest to verify failure**

Run: `npx vitest run src/components/__tests__/M7Features.test.tsx src/widgets/__tests__/Widgets.test.tsx` (in `apps/app`)
Expected: FAIL.

- [ ] **Step 3: Implement `StrongAlertWindow.tsx` and Settings tabs upgrades**

Key exact details:
- `StrongAlertWindow.tsx`:
  - Load `preferences` + `reminderSettings` + optional `reminderSoundReadDataUrl()` on mount.
  - Wrap root card in `motion.div` sliding in cleanly from bottom-right (`initial={{ opacity: 0, x: 24, y: 10 }} animate={{ opacity: 1, x: 0, y: 0 }}`).
  - Render `alert.rendered_title` / `alert.rendered_body` (with safe fallback to `alert.title`).
  - Render dynamic `preferences.reminder_snooze_presets` buttons, `preferences.default_focus_minutes` on focus button, `preferences.default_icebreaker_minutes` on icebreaker button, and conditional escalation caption based on `preferences.reminder_auto_escalate_on_snooze`.
  - Play configured `sound_preset` / `strong_sound_preset` via `playReminderSound` at `sound_volume` (looping for strong, one-shot for soft).
  - For soft alerts when `windows_soft_popup_auto_close_sec > 0`, show subtle bottom progress bar that pauses on hover and closes window on expiry.
- `SettingsAppearanceModal.tsx`: rename left nav tabs to `外观与动效`, `提醒与个性化`, `数据与同步`, `AI 与记忆`; add「动画强度（流畅 / 炫酷 / 极简）」and「主页日历默认形态（大数字 / 小数字）」cards to `外观与动效`.
- `SettingsDesktopTab.tsx`:
  - Windows cards: 悬浮胶囊、快捷入口与自启、**提醒通道与防打扰**（右下角卡片总/轻/强开关、Windows 系统通知总/轻/强开关、不抢前台焦点开关、轻提醒自动收起秒数）、**提醒音效与本地音频**（轻/强预设下拉、音量滑块、导入本地音频 `<input type="file">` + 清除 + 试听）、**个性化提醒文案模板**（标题模板、正文模板、可用变量点击插入胶囊、实时示例预览）、**默认习惯与专注参数**（稍后分钟数预设、二次自动升强开关、默认专注/休息/破冰时长、默认新建任务优先级/抗拒度/提醒模式/全天提醒时刻）+ 分区「恢复默认」按钮。
  - Android cards: retain HyperOS 4 permissions + add **日历读写权限** item; add **双通道提醒与系统日历同步** card（独立「Faro 本地闹钟」开关 + 独立「同步到手机系统日历」开关 + 目标系统日历下拉选择 + 无提醒任务默认提前分钟数 + 同步全天任务开关 + 同步天数 + 立即同步按钮）+ 自定义本地音频导入（注明用于锁屏强提醒 `MediaPlayer`）。
- `SettingsBackupTab.tsx`: `faro-backup-${dateStamp}.json`.
- `SettingsSyncTab.tsx`: placeholder `faro://pair?...` and parser accepting both `faro://` and legacy `didalike://` (also update `crates/dida-core/src/sync/pairing.rs` QR URI prefix to `faro://pair?...` if emitted from core — verify & keep legacy parser compatible!).
- `SettingsAiMemoryTab.tsx`: update BYOA MCP card copy to reflect 39 full-control tools (`faro mcp` / `/mcp`).

- [ ] **Step 4: Run full frontend test suite & build**

Run: `npx tsc --noEmit && npx vitest run && npm run build` (in `apps/app`)
Expected: 0 TypeScript errors, 100% Vitest tests PASS, Vite production build succeeds.

- [ ] **Step 5: Commit**

```bash
git add apps/app/src
git commit -m "feat(ui): upgrade bottom-right alert window, full personalization settings & Faro branding"
```

---

### Task 10: Full Verification, Release Builds (Windows + Android HyperOS 4 APK) & Docs Update

**Files:**
- Modify: `DEVLOG.md`
- Modify: `README.md`
- Update release binaries: `release/FaroApp.exe`, `release/faro.exe`, `release/dida.exe`, `release/Faro-HyperOS4-arm64-release.apk`

**Interfaces:**
- Consumes: Tasks 1–9 complete.

- [ ] **Step 1: Run full Rust + Frontend automated test suites**

Run:
- Frontend (`apps/app`): `npx tsc --noEmit && npx vitest run && npm run build`
- Rust Release (root): `cargo test -p dida-core --release --offline && cargo test -p dida-ffi --release --offline && cargo test -p dida-cli --release --offline && cargo test -p dida-app --release --features custom-protocol --offline`
Expected: 0 failures across every crate and frontend suite.

- [ ] **Step 2: Build Windows Release binaries & verify silent RAM + live MCP**

Run:
```powershell
cargo build --release -p dida-app --features custom-protocol --offline
cargo build --release -p dida-cli --offline
```
Verify:
- Copy `target/release/FaroApp.exe`, `faro.exe`, `dida.exe` into `release/`.
- Launch `FaroApp.exe --silent` in an isolated temp `DIDA_DB_PATH` / `DIDA_IPC_FILE`, confirm WebView2 child count == 0, Rust Private memory `<= 11 MB`, and live `POST /mcp` returns all 39 tools with `serverInfo.name == "faro-mcp"`, then cleanly terminate the test process.

- [ ] **Step 3: Build & verify Android HyperOS 4 `arm64-v8a` signed APK**

Run:
```powershell
pwsh -NoProfile -ExecutionPolicy Bypass -File "scripts/build-android-apk.ps1"
```
Verify:
- APK size `<= 13 MB`
- `apksigner verify --verbose` passes
- Single `arm64-v8a/libdida_app_lib.so` with all `22 / 22` JNI symbols exported
- Copy signed APK to `release/Faro-HyperOS4-arm64-release.apk`.

- [ ] **Step 4: Update `DEVLOG.md` & `README.md` with M7 summary and measured metrics, then commit**

```bash
git add DEVLOG.md README.md release/
git commit -m "docs(m7): record M7 verification snapshot and update release artifacts"
```
