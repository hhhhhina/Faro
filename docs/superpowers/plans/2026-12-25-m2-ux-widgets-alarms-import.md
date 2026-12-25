# M2 Desktop Experience & UX Upgrades Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver M2 Windows deep desktop capabilities (wallpaper-embedded desktop widgets, floating Pomodoro capsule, system tray with main-WebView RAM release, `Ctrl+Alt+Space` global quick-capture with Chinese NLP, local multi-mode soft/strong reminder scheduler, TickTick CSV / `.ics` / lossless JSON backup IO) alongside 7 user-requested UX upgrades (clickable Priority switcher popover, grouped Inbox/Today/Next7 switcher, inline main-task subtask creation + unified Markdown/Subtask canvas, streamlined Custom Recurrence builder, Things 3/Linear/TickTick/Amie spring animations via `motion/react`, 3D colored Cylinder Pie Chart for focus stats, and tag-based filtering).

**Architecture:** Extend `dida-core` with additive SQLite migration `0002`, tag aggregation, Chinese NLP quick-capture parser, deterministic reminder polling/snooze engine, and data IO (`ticktick_csv`, `ics`, `backup`). Expose new commands in `dida-cli` and `apps/app/src-tauri`, add Windows native modules (`desktop_win.rs`, `tray.rs`, `windows.rs`, `reminders.rs`) with a lightweight multi-entry Vite target (`widget.html`) sharing WebView2, and upgrade the React 19 UI with `motion/react` animations and the custom SVG 3D cylinder pie chart.

**Tech Stack:** Rust (`dida-core`, `dida-cli`, `dida-app`), Tauri v2 (`protocol-asset`, `tray-icon`, `custom-protocol`), `tauri-plugin-global-shortcut` v2, `window-vibrancy`, `windows-sys`, `csv`, React 19, TypeScript, Tailwind CSS v4, `motion` (`motion/react`), Zustand v5, Vitest + Testing Library.

**Spec:** `docs/superpowers/specs/2026-12-25-didalike-design.md` (Sections 6, 8, 9.1, 10, 11) + User UX Feedback (2026-12-25).

## Global Constraints

- **Toolchain & offline parity:** Build on Windows `stable-x86_64-pc-windows-gnu` (prepend `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"`); use `--registry=https://registry.npmmirror.com` for npm installs; zero VPN, zero Google Calendar, zero Google FCM dependencies anywhere.
- **SQLite & Sync invariants:** All synced domain mutations run inside `DidaDb::with_immediate_tx`, allocate monotonic `hlc` inside the transaction AFTER validation/no-op checks, and record `sync_ops`. Device-local metadata (`local_appearance_config`, `reminder_fires`) MUST NOT record `sync_ops` or advance HLC.
- **Double-option patch semantics:** `UpdateTaskInput`/`UpdateTaskPatch`, `UpdateListInput`/`UpdateListPatch`, `UpdateHabitInput`/`UpdateHabitPatch` keep `deserialize_double_option` so omitted (`None`) vs explicit clear (`Some(None)`) round-trips cleanly.
- **Anti-goal #2 (Desktop memory):** Closing the `main` window to tray MUST destroy the `main` WebView window (releasing RAM) while keeping IPC server, reminder scheduler, global shortcut, tray icon, and active desktop widgets alive; desktop widgets load the dedicated lightweight `widget.html` Vite entry sharing the single WebView2 environment.
- **Anti-goal #3 (Habit isolation):** Habits remain strictly isolated from tasks, never mixed into task lists or Eisenhower matrix, and never show red overdue badges.
- **Motion accessibility:** Wrap React roots in `<MotionConfig reducedMotion="user">` so OS reduced-motion preferences disable spring motion cleanly.
- **Standalone release assets:** `cargo test -p dida-app --features custom-protocol` and `cargo build --release -p dida-app --features custom-protocol` MUST embed both `index.html` and `widget.html` from `apps/app/dist`.
- **Appearance deferral:** Preserve existing appearance studio controls intact; do NOT redesign or expand visual theme customization beyond integrating M2 tabs cleanly.

## Review Focus

1. **TickTick CSV preamble + UTF-8 BOM + out-of-order `parentId`:** Real TickTick CSV exports prepend 5–6 metadata rows before the header and may emit child rows before parent rows -> Task 2 tests BOM + preamble skipping + child-before-parent hierarchy restoration.
2. **Reminder deduplication & snooze across polling ticks:** 15s polling must never double-fire the same `(task_id, occurrence_key, reminder_id)`, must respect `snooze_until_ms`, and must stay silent after dismiss -> Task 1 tests idempotent fire tracking, snooze deferral, and dismiss suppression.
3. **Close-to-tray destruction vs explicit Quit:** Closing `main` must keep the backend alive and recreate `main` when re-opened from tray, while explicit Quit must allow exit and tear down IPC -> Task 6 tests `TrayLifecycle` state transitions and window-creation descriptors.
4. **Chinese NLP quick-capture edge cases:** Inputs with no explicit date (`15:00-16:30 评审 #工作`), inverted time range (`16:00-15:00`), missing title after stripping tokens, or `#` inside URLs (`https://example.com#sec`) -> Task 1 tests all four edge cases without crashing or producing invalid timestamps.
5. **3D Cylinder Pie Chart degenerate slices:** 0 focus sessions, 1 single 100%-share task (full 360° arc where start == end would collapse an SVG arc), and tiny 0.5% slivers -> Task 5 tests 0-slice empty state, single 100% cylinder geometry with finite non-NaN SVG paths, and multi-slice hover elevation.

---

### Task 1: Core Migration 0002, Tag Listing, Chinese Quick-Capture NLP & Reminder Engine (`dida-core` + `dida-cli`)

**Files:**
- Create: `crates/dida-core/migrations/0002_m2_indexes_and_reminders.sql`
- Create: `crates/dida-core/src/nlp.rs`
- Create: `crates/dida-core/src/reminders.rs`
- Modify: `crates/dida-core/src/db.rs`
- Modify: `crates/dida-core/src/models.rs`
- Modify: `crates/dida-core/src/repo/tasks.rs`
- Modify: `crates/dida-core/src/ipc_protocol.rs`
- Modify: `crates/dida-core/src/lib.rs`
- Modify: `crates/dida-cli/src/commands.rs`
- Modify: `crates/dida-cli/tests/cli_integration.rs`

**Interfaces:**
- Consumes: `DidaDb`, `TaskRepo`, `RecurrenceEngine`, `HolidayCalendar`, `Priority`, `ReminderMode`, `DEFAULT_ALL_DAY_REMINDER_TIME`.
- Produces:
  - `TagWithCount { pub name: String, pub color: Option<String>, pub task_count: i64 }`
  - `TaskRepo::list_tags(db: &DidaDb) -> Result<Vec<TagWithCount>>`
  - `QuickCaptureDraft { pub title: String, pub start_date: Option<String>, pub end_date: Option<String>, pub start_at: Option<i64>, pub end_at: Option<i64>, pub is_all_day: bool, pub priority: Priority, pub tags: Vec<String> }`
  - `parse_quick_capture(raw: &str, now_ms: i64, tz: &str) -> Result<QuickCaptureDraft>`
  - `DueReminder { pub fire_key: String, pub task_id: String, pub occurrence_key: String, pub reminder_id: String, pub title: String, pub mode: ReminderMode, pub fire_at_ms: i64, pub start_at: Option<i64>, pub start_date: Option<String>, pub is_all_day: bool }`
  - `ReminderScheduler::poll_due(db: &DidaDb, cal: &HolidayCalendar, now_ms: i64, lookback_ms: i64, tz: &str) -> Result<Vec<DueReminder>>`
  - `ReminderScheduler::mark_fired(db: &DidaDb, fire_key: &str, task_id: &str, occurrence_key: &str, reminder_id: &str, fired_at_ms: i64) -> Result<()>`
  - `ReminderScheduler::snooze(db: &DidaDb, fire_key: &str, task_id: &str, occurrence_key: &str, reminder_id: &str, snooze_until_ms: i64) -> Result<()>`
  - `ReminderScheduler::dismiss(db: &DidaDb, fire_key: &str, task_id: &str, occurrence_key: &str, reminder_id: &str, dismissed_at_ms: i64) -> Result<()>`
  - `IpcCommand::Tags` + CLI `dida tags [--json]`

- [ ] **Step 1: Write migration `0002_m2_indexes_and_reminders.sql` and wire into `db.rs`**

Add `CREATE INDEX IF NOT EXISTS idx_task_tags_tag ON task_tags(tag_id);` and local-only table `reminder_fires (fire_key TEXT PRIMARY KEY, task_id TEXT NOT NULL, occurrence_key TEXT NOT NULL, reminder_id TEXT NOT NULL, fired_at INTEGER, snooze_until INTEGER, dismissed_at INTEGER, updated_at INTEGER NOT NULL)`. Run migration `0002` idempotently in `db.rs` via `schema_migrations` version `2`.

- [ ] **Step 2: Write failing unit tests for `TaskRepo::list_tags`, `parse_quick_capture`, and `ReminderScheduler`**

Pin all Review Focus #2 and #4 cases:
- `list_tags_counts_active_todo_tasks_and_excludes_deleted_and_done`
- `quick_capture_parses_chinese_relative_dates_time_ranges_tags_and_priorities` (`明天 15:00-16:30 整理周报 #工作 !高`, `后天 09:30 体检`, `下周一 开会 !中`, `今天 买菜 #生活`)
- `quick_capture_handles_time_only_inverted_range_url_hash_and_empty_title` (Review Focus #4: `15:00-16:30 评审 #工作` defaults to today; `16:00-15:00 冲突测试` does not emit `end_at < start_at`; `查看 https://example.com#section #文档` preserves URL fragment and only extracts `#文档`; `!高 #工作` with no remaining title falls back cleanly or returns `Validation` error consistently)
- `reminder_scheduler_polls_timed_and_all_day_reminders_and_deduplicates_fires` (Review Focus #2: fixed-time all-day default `09:00`, timed `offset_minutes = -15`, recurring projection, `mark_fired` prevents re-poll, `snooze` hides until `snooze_until_ms` then re-emits once, `dismiss` suppresses permanently, zero `sync_ops` written and HLC unchanged)

- [ ] **Step 3: Run targeted tests to verify RED**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core`
Expected: FAIL (missing modules/symbols).

- [ ] **Step 4: Implement `TagWithCount` + `TaskRepo::list_tags`, `nlp.rs`, `reminders.rs`, and `dida tags` CLI command**

- `TaskRepo::list_tags`: query active `tags` joined with active non-deleted, non-done `tasks` via `task_tags` (grouping by `tags.id`), sorted by `task_count DESC, LOWER(name) ASC`. Return only tags with `deleted_at IS NULL` (include tags with `task_count > 0` or recently created active tags — include all non-deleted tags with accurate `task_count`, filtering `task_count > 0` in SQL `HAVING COUNT(...) > 0` so stale orphan tags don't clutter Sidebar).
- `nlp.rs`: pure deterministic parser using `chrono` + `chrono_tz` (no regex crate bloat needed — token/span scanner): supports `今天`/`明天`/`后天`/`大后天`/`下周[一二三四五六日天]`/`周[一二三四五六日天]`/`YYYY-MM-DD`, `HH:MM-HH:MM` and single `HH:MM`, `#tag` (only at start-of-string or preceded by whitespace so URL `#frag` is untouched), and priority markers `!高`/`!中`/`!低`/`!无`/`!3`/`!2`/`!1`/`p1`/`p2`/`p3` (at token boundaries). Reject empty stripped title with `DidaError::Validation`.
- `reminders.rs`: project active tasks across `[today - 1d, today + 1d]` in `tz`, compute `fire_at_ms` per reminder (`fixed_time` on `occ.start_date` or `occ.start_at + offset_minutes * 60_000`), skip completed/skipped occurrences and deleted/done tasks, consult `reminder_fires` (`dismissed_at IS NOT NULL` => skip; `snooze_until` => due iff `now_ms >= snooze_until`; `fired_at IS NOT NULL` => skip), return sorted `Vec<DueReminder>`. `fire_key = format!("{task_id}::{occurrence_key}::{reminder_id}")`. Never allocate HLC or write `sync_ops` in `reminder_fires`.
- Wire `IpcCommand::Tags` in `ipc_protocol.rs` and `dida tags` in `dida-cli/src/commands.rs`, plus integration test in `cli_integration.rs`.

- [ ] **Step 5: Run tests to verify GREEN and commit**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core -p dida-cli`
Expected: PASS (0 failures).

```bash
git add crates/dida-core crates/dida-cli
git commit -m "feat(core,cli): add migration 0002, tag counts, Chinese NLP parser, and reminder scheduler"
```

---

### Task 2: Data Import/Export (`dida-core` + `dida-cli`): TickTick CSV, `.ics` iCalendar, and Lossless JSON Backup

**Files:**
- Modify: `crates/dida-core/Cargo.toml` (add `csv = "1"`)
- Create: `crates/dida-core/src/io/mod.rs`
- Create: `crates/dida-core/src/io/backup.rs`
- Create: `crates/dida-core/src/io/ticktick_csv.rs`
- Create: `crates/dida-core/src/io/ics.rs`
- Modify: `crates/dida-core/src/lib.rs`
- Modify: `crates/dida-core/src/ipc_protocol.rs`
- Modify: `crates/dida-cli/src/commands.rs`
- Modify: `crates/dida-cli/tests/cli_integration.rs`

**Interfaces:**
- Consumes: `DidaDb`, `ListRepo`, `TaskRepo`, `HabitRepo`, `FocusRepo`, `ThemeRepo`, `RecurrenceRule`.
- Produces:
  - `BackupRestoreMode { Merge, Replace }`
  - `BackupRestoreSummary { pub folders: usize, pub lists: usize, pub tasks: usize, pub habits: usize, pub habit_logs: usize, pub focus_sessions: usize, pub theme_restored: bool }`
  - `export_full_backup_json(db: &DidaDb) -> Result<String>`
  - `import_full_backup_json(db: &DidaDb, raw_json: &str, mode: BackupRestoreMode) -> Result<BackupRestoreSummary>`
  - `ImportPreview { pub format: String, pub list_names: Vec<String>, pub total_items: usize, pub subtask_count: usize, pub duplicate_count: usize, pub sample_titles: Vec<String>, pub warnings: Vec<String> }`
  - `ImportResult { pub imported_lists: usize, pub imported_tasks: usize, pub imported_subtasks: usize, pub skipped_duplicates: usize, pub warnings: Vec<String> }`
  - `preview_ticktick_csv(db: &DidaDb, raw_csv: &str) -> Result<ImportPreview>`
  - `import_ticktick_csv(db: &DidaDb, raw_csv: &str, skip_duplicates: bool) -> Result<ImportResult>`
  - `preview_ics(db: &DidaDb, raw_ics: &str, target_list_id: Option<&str>) -> Result<ImportPreview>`
  - `import_ics(db: &DidaDb, raw_ics: &str, target_list_id: Option<&str>, skip_duplicates: bool) -> Result<ImportResult>`
  - CLI commands: `dida backup export [--out <path>]`, `dida backup restore --file <path> [--mode merge|replace]`, `dida import ticktick --file <path> [--dry-run] [--allow-duplicates]`, `dida import ics --file <path> [--list <name>] [--dry-run] [--allow-duplicates]`.

- [ ] **Step 1: Write failing tests covering full backup round-trip, TickTick CSV (Review Focus #1), and `.ics` import**

Tests in `crates/dida-core/src/io/`:
- `full_backup_export_and_restore_roundtrips_all_entities_in_replace_and_merge_modes` (verifies lists, folders, nested tasks, reminders, tags, occurrences, habits, habit_logs, focus_sessions, theme_config survive export -> fresh DB restore, and `local_appearance_config` is NOT clobbered/exported in synced fields).
- `ticktick_csv_skips_bom_and_metadata_preamble_and_links_out_of_order_parent_ids` (Review Focus #1: UTF-8 BOM + 5 TickTick metadata preamble lines + child row appearing BEFORE parent row with `parentId` + priorities `0/1/3/5` + tags + `RRULE:FREQ=WEEKLY;BYDAY=MO,WE` + dedup on second import).
- `ics_importer_handles_folded_lines_vevent_vtodo_all_day_tzid_and_rrule` (RFC 5545 `\r\n ` folded description, `VEVENT` with `DTSTART;TZID=Asia/Shanghai:...` and `DTEND`, all-day `DTSTART;VALUE=DATE:20261226`, `VTODO` with `DUE`, `CATEGORIES`, `RRULE:FREQ=DAILY;INTERVAL=2`, dedup).

- [ ] **Step 2: Run tests to verify RED**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core`
Expected: FAIL.

- [ ] **Step 3: Implement `io/{mod,backup,ticktick_csv,ics}.rs` and wire CLI commands**

- `backup.rs`: serialize versioned `{ schema_version: 1, exported_at_ms, folders, lists, tasks, occurrences, habits, habit_logs, focus_sessions, theme_config }`. Restore inside `db.with_immediate_tx`: `Replace` clears existing user tables cleanly (preserving `device_id` and `local_appearance_config`); `Merge` inserts missing IDs via `INSERT OR IGNORE` / updates newer rows, recording `sync_ops` inside tx.
- `ticktick_csv.rs`: strip UTF-8 BOM, scan lines until finding header containing `Title` (case-insensitive), parse via `csv::ReaderBuilder::new().flexible(true)`. Map TickTick priority (`5 -> High`, `3 -> Medium`, `1 -> Low`, `0 -> None`), status (`2 -> Done`, `0 -> Todo`), dates (`ISO8601` / `YYYY-MM-DD`), tags (comma-separated), and basic `RRULE`. Perform 2-pass insertion in a single transaction: pass 1 creates/reuses lists and inserts root tasks (mapping `taskId -> new_uuid`), pass 2 inserts children referencing mapped `parentId` (topologically ordered by depth, falling back to root if dangling `parentId` with a warning).
- `ics.rs`: unfold `\r\n ` / `\r\n\t` / `\n ` / `\n\t`, parse `BEGIN:VEVENT`..`END:VEVENT` and `BEGIN:VTODO`..`END:VTODO`, unescape `\,` `\;` `\n`, map `RRULE` (`DAILY`/`WEEKLY`/`MONTHLY`/`YEARLY`) to `RecurrenceRule`, insert inside a single transaction with `skip_duplicates` check on `(title, list_id, start_date, start_at)`.
- Wire `IpcCommand` variants & CLI subcommands (`dida backup export|restore`, `dida import ticktick|ics`) + integration test in `crates/dida-cli/tests/cli_integration.rs`.

- [ ] **Step 4: Run tests to verify GREEN and commit**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-core -p dida-cli`
Expected: PASS (0 failures).

```bash
git add Cargo.lock crates/dida-core crates/dida-cli
git commit -m "feat(core,cli): add TickTick CSV, iCalendar .ics, and full JSON backup IO"
```

---

### Task 3: Motion System (`motion/react`), Priority Switcher Popover, Grouped Inbox/Today/Next7 Switcher & Tag Filtering

**Files:**
- Modify: `apps/app/package.json` & `apps/app/package-lock.json` (install `motion`)
- Modify: `apps/app/src-tauri/src/commands.rs` & `apps/app/src-tauri/src/lib.rs` (expose `tags_list`)
- Modify: `apps/app/src/lib/api.ts` (`TagWithCount`, `api.tagsList`, `createTaskFilter.tag`)
- Modify: `apps/app/src/stores/appStore.ts` (`tags: TagWithCount[]`, `ActiveView` adds `{ key: "tag"; tag: string }`)
- Create: `apps/app/src/components/MotionPrimitives.tsx`
- Create: `apps/app/src/components/PriorityPicker.tsx`
- Modify: `apps/app/src/App.tsx` (wrap in `<MotionConfig reducedMotion="user">`, animate view switching)
- Modify: `apps/app/src/components/Sidebar.tsx` (grouped collapsible "任务" slot for 收集箱/今天/最近7天 + collapsible "标签" filter list + `layoutId` active pill)
- Modify: `apps/app/src/components/TaskListView.tsx` (clickable `PriorityPicker` on task rows & quick-add bar, top segmented `收集箱 | 今天 | 最近7天` `layoutId` switcher pill, clickable `#tag` chips navigating to tag filter view, auto-attaching tag on quick-add inside tag view, animated checkboxes + `AnimatePresence` layout list)
- Modify: `apps/app/src/components/__tests__/TaskViews.test.tsx`

**Interfaces:**
- Consumes: `TaskRepo::list_tags` (Task 1), `useAppStore`, `motion/react`.
- Produces:
  - Tauri command `tags_list() -> Result<Vec<TagWithCount>, String>`
  - `PriorityPicker` component: `PriorityPickerProps { value: Priority; onChange: (p: Priority) => void; disabled?: boolean; compact?: boolean; triggerLabel?: string }`
  - `MotionPrimitives.tsx`: `SPRING_SNAPPY`, `SPRING_SMOOTH`, `SPRING_BOUNCY`, `AnimatedCheckbox`, `SpringPopover`, `SmoothCollapse`.
  - `ActiveView` includes `{ key: "tag"; tag: string }`.

- [ ] **Step 1: Install `motion` and expose `tags_list` in Tauri & `api.ts`**

Run in `apps/app`: `npm install motion --registry=https://registry.npmmirror.com`
Add `tags_list` Tauri command in `commands.rs` and register in `lib.rs`. Update `api.ts` and `appStore.ts` (`refreshAll` fetches `api.tagsList()` alongside `listsAll`; `getTaskFilterForView` handles `view.key === "tag"`).

- [ ] **Step 2: Write failing Vitest tests in `TaskViews.test.tsx`**

Add tests pinning the user's items #1, #2, #5, #7:
- `clicking priority badge opens switcher popover and updates task priority on click`
- `sidebar groups inbox today and next7 in one expandable slot and task header switches between them`
- `sidebar tags section and clicking a tag chip filters tasks by tag and quick-add inherits active tag`

- [ ] **Step 3: Run Vitest to verify RED**

Run in `apps/app`: `npx vitest run src/components/__tests__/TaskViews.test.tsx`
Expected: FAIL.

- [ ] **Step 4: Implement `MotionPrimitives.tsx`, `PriorityPicker.tsx`, and update `App.tsx`, `Sidebar.tsx`, `TaskListView.tsx`**

- `MotionPrimitives.tsx`:
  - Calibrated springs inspired by Things 3 / Linear / TickTick / Amie (`SPRING_SNAPPY = { type: "spring", stiffness: 520, damping: 34 }`, `SPRING_SMOOTH = { type: "spring", stiffness: 360, damping: 30 }`, `SPRING_BOUNCY = { type: "spring", stiffness: 460, damping: 22 }`).
  - `AnimatedCheckbox`: spring press (`whileTap={{ scale: 0.84 }}`), animated SVG checkmark `pathLength`, subtle burst ring on check.
  - `SpringPopover`: `AnimatePresence` scale/y/opacity pop with outside-click & Escape dismiss.
  - `SmoothCollapse`: `AnimatePresence initial={false}` smooth `height: 0 -> auto` + opacity accordion.
- `PriorityPicker.tsx`: clicking the flag pill pops open a compact horizontal floating bar (`无 / 低 / 中 / 高`) with color-coded icons; clicking a button immediately calls `onChange(priority)` and closes. Used on every task row (even `none` shows a subtle hover/visible flag icon so users can click to assign priority directly from the list!), inside the Quick Add bar, and inside `TaskDetailDrawer`.
- `Sidebar.tsx`:
  - Single collapsible **"任务"** slot row (with `ChevronDown`/`ChevronRight` + active sub-badge showing `收集箱`/`今天`/`近7天`) expanding smoothly via `SmoothCollapse` to reveal `收集箱`, `今天`, `最近7天` (default expanded or toggled on click; clicking the header expands/toggles cleanly).
  - Collapsible **"标签"** section listing `tags` from `useAppStore` (`#name` + active `task_count` badge) with filter click -> `setActiveView({ key: "tag", tag: t.name })`.
  - Shared-layout `motion.span layoutId="sidebar-active-pill"` indicator behind the active nav item.
- `TaskListView.tsx`:
  - When `activeView.key` is `inbox` | `today` | `next7`, render a crisp segmented tab bar (`收集箱 | 今天 | 最近7天`) with `motion.span layoutId="task-scope-pill"` right in the header so switching takes 1 click with gliding pill motion.
  - When `activeView.key === "tag"`, header displays `#<tag>` with a `清除筛选` pill back to Today; quick-add attaches `tags: [activeView.tag]`.
  - Clicking any `#tag` badge on a task row stops propagation and navigates to `{ key: "tag", tag }`.
  - Wrap task rows in `AnimatePresence mode="popLayout"` + `motion.div layout` and use `AnimatedCheckbox` + `PriorityPicker`.

- [ ] **Step 5: Run Rust & frontend checks to verify GREEN and commit**

Run:
- `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-app`
- `cd apps/app && npx tsc --noEmit && npx vitest run`
Expected: PASS (0 TS errors, all Vitest tests pass).

```bash
git add apps/app
git commit -m "feat(app): add motion primitives, priority popover, grouped task switcher, and tag filtering"
```

---

### Task 4: Direct Main-Task Subtask Creation, Unified Markdown/Subtask Canvas & Streamlined Custom Recurrence Builder

**Files:**
- Create: `apps/app/src/components/CustomRecurrencePicker.tsx`
- Modify: `apps/app/src/components/TaskListView.tsx` (inline `+ 子任务` on each main task row)
- Modify: `apps/app/src/components/TaskDetailDrawer.tsx` (use `PriorityPicker`, replace preset dropdown with `CustomRecurrencePicker`, merge separate Subtasks & Markdown Notes sections into one unified "内容与子任务" workspace with interactive checklist + promote-to-subtask + inline subtask add)
- Modify: `apps/app/src/components/__tests__/TaskViews.test.tsx`

**Interfaces:**
- Consumes: `PriorityPicker`, `MotionPrimitives` (Task 3), `useAppStore`, `RecurrenceRule`.
- Produces:
  - `CustomRecurrencePickerProps { rule: RecurrenceRule | null; anchorDate: string; disabled?: boolean; onChange: (rule: RecurrenceRule | null) => void }`
  - `formatRecurrenceSummary(rule: RecurrenceRule | null): string` (shared helper for concise Chinese summary pills on task rows & drawer).

- [ ] **Step 1: Write failing Vitest tests in `TaskViews.test.tsx`**

Pin user items #3 and #4:
- `allows adding a subtask directly inline on a main task row in TaskListView`
- `TaskDetailDrawer merges subtasks and Markdown notes into one unified section supporting interactive checklists and inline subtask creation`
- `CustomRecurrencePicker opens custom builder without preset wall and applies custom weekly/lunar/after-completion rules`

- [ ] **Step 2: Run Vitest to verify RED**

Run in `apps/app`: `npx vitest run src/components/__tests__/TaskViews.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Implement `CustomRecurrencePicker.tsx`, inline subtask row composer in `TaskListView.tsx`, and unified notes+subtasks in `TaskDetailDrawer.tsx`**

- `TaskListView.tsx`:
  - Add a subtle `+ 子任务` icon button (`aria-label="添加子任务 <title>"`) on each non-trash task row.
  - Clicking toggles an animated inline composer (`SmoothCollapse`) directly beneath that row (`input` + Enter saves `createTask({ title, parent_task_id: task.id, list_id: task.list_id, is_all_day: true })` and ensures the parent row is expanded; Escape cancels).
  - Show concise `formatRecurrenceSummary(...)` on recurring task badges instead of generic `"重复"`.
- `TaskDetailDrawer.tsx`:
  - Replace the static priority button row with `PriorityPicker`.
  - Replace the 10-option recurrence `<select>` + sprawling inline forms with `CustomRecurrencePicker`: shows `不重复` or summary badge + `×` clear button; clicking opens a clean spring popover ("自定义重复") where user picks repeat interval + unit (`天`/`周`/`月`/`年`/`农历月`/`农历年`/`法定工作日`/`法定节假日`/`完成后`) and only the relevant unit controls, then clicks `应用` (or `不重复`).
  - **Unified "内容与子任务" workspace** (single section — remove the separate "子任务" and "Markdown 备注" dividers!):
    - Top bar: title `内容与子任务` (showing subtask progress badge e.g. `1/3` when subtasks exist) + compact `编辑` / `预览` mode pill + `+ 子任务` quick-focus button.
    - Inside ONE unified glass container:
      1. **Direct Subtask Checklist Block** (real first-class `tasks` children): check off with `AnimatedCheckbox`, click title to drill into child details, plus sleek borderless inline `+ 添加子任务，回车创建...` input right inside the document flow.
      2. **Markdown Notes & Interactive Checklist Area** directly below (no hard section wall): in `编辑` mode, clean auto-growing textarea supporting Markdown & `- [ ]` checklists (with a subtle helper action: if the draft contains `- [ ] xxx` lines, show a compact button `将 Markdown 待办转为子任务` that promotes them into real subtasks and strips/syncs cleanly); in `预览` mode, clicking any `- [ ]` checkbox toggles `- [x]` and persists `notes_md` immediately!
  - Animate `TaskDetailDrawer` entrance/exit smoothly with `motion.aside`.

- [ ] **Step 4: Run Vitest & typecheck to verify GREEN and commit**

Run in `apps/app`: `npx tsc --noEmit && npx vitest run`
Expected: PASS.

```bash
git add apps/app/src
git commit -m "feat(app): add inline main-task subtasks, unified markdown/subtask canvas, and custom recurrence builder"
```

---

### Task 5: 3D Colored Cylinder Pie Chart for Focus Stats & Cross-View Spring Micro-Interactions

**Files:**
- Create: `apps/app/src/components/CylinderPieChart.tsx`
- Modify: `apps/app/src/components/PomodoroView.tsx` (integrate `CylinderPieChart` + `layoutId` mode switcher + animated timer states)
- Modify: `apps/app/src/components/HabitsView.tsx` (elastic check-in button spring + animated progress bars & list layout)
- Modify: `apps/app/src/components/EisenhowerView.tsx` (animated quadrant cards + `PriorityPicker` quick switch)
- Modify: `apps/app/src/components/calendar/CalendarView.tsx` (`layoutId` Day/Week/Month switcher pill + smooth view crossfade)
- Modify: `apps/app/src/components/__tests__/HabitsAndPomodoro.test.tsx`

**Interfaces:**
- Consumes: `FocusStats`, `TaskFocusStat`, `MotionPrimitives` (Task 3).
- Produces:
  - `CylinderPieSlice { id: string; label: string; value: number; subtitle?: string; color?: string }`
  - `CylinderPieChartProps { slices: CylinderPieSlice[]; emptyText?: string; formatValue?: (v: number) => string }`
  - `SLICE_PALETTE: readonly string[]` (8 vivid, distinct accessible colors).

- [ ] **Step 1: Write failing Vitest tests in `HabitsAndPomodoro.test.tsx`**

Pin user items #5 and #6 + Review Focus #5:
- `CylinderPieChart renders empty state when slices are empty or total is zero`
- `CylinderPieChart renders valid non-NaN 3D cylinder paths for a single 100% slice` (Review Focus #5)
- `CylinderPieChart renders distinct colors per task slice and highlights hovered/clicked slice in PomodoroView`

- [ ] **Step 2: Run Vitest to verify RED**

Run in `apps/app`: `npx vitest run src/components/__tests__/HabitsAndPomodoro.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Implement `CylinderPieChart.tsx` and enhance `PomodoroView`, `HabitsView`, `EisenhowerView`, `CalendarView`**

- `CylinderPieChart.tsx`:
  - Custom responsive SVG isometric **3D Cylinder Pie Chart** (`rx`, `ry = rx * 0.56`, extrusion depth `depth = 26`):
    - Distinct vivid 8-color palette (`#3b82f6`, `#10b981`, `#f59e0b`, `#ec4899`, `#8b5cf6`, `#06b6d4`, `#f97316`, `#14b8a6`), automatically computing a 25% darker shade for each slice's 3D extruded cylindrical side wall and subtle inner top highlight.
    - Handles single 100% slice via two 180° elliptical half-arcs (preventing SVG `A` degenerate collapse!) + full front cylindrical wall (`0..π`).
    - Splits any slice crossing the front-facing hemisphere (`sin(θ) > 0`, i.e., `0..π`) cleanly so front cylinder walls layer in exact painter's order (back slices -> side walls -> top faces -> front-most slices), with zero Z-fighting!
    - Interactive hover/click on slice OR legend row: smoothly lifts the active slice upward and radially outward (`motion.g animate={{ x: dx, y: dy - 6 }}` with `SPRING_SNAPPY`), dims other slices slightly, and shows a crisp floating center/top summary readout (task title, formatted duration, percentage, session count).
- `PomodoroView.tsx`: replace monochrome horizontal task bars with `CylinderPieChart` fed from `stats.by_task`, add `layoutId="pomodoro-mode-pill"` to the Countdown/Countup tab switcher, and animate feedback/overtime banners via `AnimatePresence`.
- `HabitsView.tsx`, `EisenhowerView.tsx`, `CalendarView.tsx`: add tactile `motion.button` springs on habit check-ins, `layoutId="calendar-mode-pill"` on Day/Week/Month tabs, and smooth `AnimatePresence` card transitions.

- [ ] **Step 4: Run Vitest & typecheck to verify GREEN and commit**

Run in `apps/app`: `npx tsc --noEmit && npx vitest run`
Expected: PASS.

```bash
git add apps/app/src
git commit -m "feat(app): add 3D colored cylinder pie chart for focus stats and cross-view spring animations"
```

---

### Task 6: Windows Native Shell — Tray, Close-to-Tray WebView Release, Win32 Desktop Layer, Global Shortcut, Autostart, Local Reminder Ticker & IO Tauri Commands

**Files:**
- Modify: `apps/app/src-tauri/Cargo.toml` (enable `tauri` `"tray-icon"`, add `tauri-plugin-global-shortcut = "2"`, `window-vibrancy = "0.8"`, and `[target.'cfg(target_os = "windows")'.dependencies] windows-sys = { version = "0.61", features = ["Win32_Foundation", "Win32_UI_WindowsAndMessaging", "Win32_System_Registry"] }`)
- Create: `apps/app/src-tauri/capabilities/widgets.json`
- Create: `apps/app/src-tauri/src/desktop_win.rs`
- Create: `apps/app/src-tauri/src/windows.rs`
- Create: `apps/app/src-tauri/src/tray.rs`
- Create: `apps/app/src-tauri/src/reminders.rs`
- Modify: `apps/app/src-tauri/src/commands.rs`
- Modify: `apps/app/src-tauri/src/lib.rs`
- Modify: `apps/app/src/lib/api.ts` (typed bindings for all new M2 Tauri commands & events)

**Interfaces:**
- Consumes: `dida-core` (`parse_quick_capture`, `ReminderScheduler`, `export_full_backup_json`, `import_full_backup_json`, `preview_ticktick_csv`, `import_ticktick_csv`, `preview_ics`, `import_ics`, `ThemeRepo`).
- Produces:
  - Window labels: `"main"`, `"widget-today"`, `"widget-calendar"`, `"widget-habits"`, `"widget-capsule"`, `"quick-capture"`, `"strong-alert"`.
  - Tauri events: `"dida://data-changed"`, `"dida://focus-sync"`, `"dida://strong-alert"`, `"dida://widget-style-changed"`.
  - Tauri commands:
    - `quick_capture_parse(raw: String, tz: Option<String>) -> Result<QuickCaptureDraft, String>`
    - `quick_capture_submit(raw: String, list_id: Option<String>, tz: Option<String>) -> Result<Task, String>`
    - `backup_export_json() -> Result<String, String>`
    - `backup_import_json(raw: String, mode: BackupRestoreMode) -> Result<BackupRestoreSummary, String>`
    - `import_ticktick_csv_preview(raw: String) -> Result<ImportPreview, String>`
    - `import_ticktick_csv(raw: String, skip_duplicates: bool) -> Result<ImportResult, String>`
    - `import_ics_preview(raw: String, target_list_id: Option<String>) -> Result<ImportPreview, String>`
    - `import_ics(raw: String, target_list_id: Option<String>, skip_duplicates: bool) -> Result<ImportResult, String>`
    - `widget_list_state() -> Result<Vec<WidgetRuntimeInfo>, String>`
    - `widget_toggle(kind: String, open: Option<bool>) -> Result<WidgetRuntimeInfo, String>`
    - `widget_set_locked(kind: String, locked: bool) -> Result<WidgetRuntimeInfo, String>`
    - `widget_save_geometry(kind: String, x: i32, y: i32, width: u32, height: u32) -> Result<(), String>`
    - `quick_capture_toggle() -> Result<(), String>`
    - `autostart_get() -> Result<bool, String>`
    - `autostart_set(enabled: bool) -> Result<bool, String>`
    - `reminder_snooze(fire_key: String, task_id: String, occurrence_key: String, reminder_id: String, minutes: i64) -> Result<(), String>`
    - `reminder_dismiss(fire_key: String, task_id: String, occurrence_key: String, reminder_id: String) -> Result<(), String>`
    - `reminder_test(mode: ReminderMode) -> Result<(), String>`
    - `focus_runtime_get() -> Result<FocusRuntimeSnapshot, String>`
    - `focus_runtime_sync(snapshot: FocusRuntimeSnapshot) -> Result<(), String>`

- [ ] **Step 1: Write failing unit tests for `TrayLifecycle` (Review Focus #3), widget descriptors, and new command helpers**

In `windows.rs` / `tray.rs` / `reminders.rs`:
- `tray_lifecycle_prevents_exit_on_main_close_and_allows_exit_only_after_explicit_quit` (Review Focus #3)
- `widget_kind_maps_to_expected_label_url_and_default_dimensions` (`today`, `calendar`, `habits`, `capsule`, `quick-capture`, `strong-alert`)
- `escape_powershell_xml_safely_sanitizes_toast_title_and_body`

- [ ] **Step 2: Run `cargo test -p dida-app` to verify RED**

Run: `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-app`
Expected: FAIL.

- [ ] **Step 3: Implement `desktop_win.rs`, `windows.rs`, `tray.rs`, `reminders.rs`, capabilities, commands, and `api.ts`**

- `desktop_win.rs` (`#[cfg(target_os = "windows")]` with clean no-op stubs on non-Windows):
  - `attach_widget_to_desktop(hwnd: isize)`: locate `SHELLDLL_DefView` (under `Progman` or `WorkerW`), apply `GWLP_HWNDPARENT` + `HWND_BOTTOM` (`SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE`) and `WS_EX_TOOLWINDOW` so the widget stays clickable on desktop, hidden from Alt+Tab/taskbar, and survives `Win+D`. Re-apply cleanly if needed.
  - `apply_soft_vibrancy(window: &tauri::WebviewWindow)`: invoke `window_vibrancy::apply_acrylic` (ignoring errors gracefully on unsupported OS versions).
  - `autostart_is_enabled()` / `set_autostart(enabled: bool)`: read/write `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `"DidaLike"` pointing to `std::env::current_exe()` (zero UAC!).
  - `show_windows_toast(title: &str, body: &str)`: spawn detached hidden `powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden` calling WinRT `Windows.UI.Notifications.ToastNotificationManager` with XML-escaped title/body (zero extra heavy WinRT build deps, 100% compatible with MinGW64 GNU target, fails silently if notifications disabled).
- `windows.rs`:
  - `TrayLifecycle` (`AtomicBool` `allow_exit`) ensuring closing `"main"` destroys the main WebView window (releasing RAM — Anti-Goal #2) while `RunEvent::ExitRequested` calls `api.prevent_exit()` unless `allow_exit` is true.
  - `ensure_main_window(app)`: focuses existing `"main"` window or dynamically recreates `"main"` via `WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))` with exact frameless transparent settings.
  - `open_or_toggle_widget(app, db, kind, open)` -> opens `widget.html?kind=<kind>` using persisted `LocalAppearanceConfig.widget_styles[kind]` geometry; desktop widgets (`today`/`calendar`/`habits`) attach via `desktop_win::attach_widget_to_desktop`; `capsule` is always-on-top mini pill; `quick-capture` is centered always-on-top Spotlight bar (`560x140`, hides on blur/Escape); `strong-alert` is centered always-on-top alert card (`420x260`) receiving `DueReminder` payload via query/state + `dida://strong-alert` event.
  - Persist moved/resized widget geometry back to `LocalAppearanceConfig.widget_styles` cleanly.
- `tray.rs`:
  - Build `TrayIconBuilder` with `app.default_window_icon()`, menu items: `打开主窗口`, `快速添加 (Ctrl+Alt+Space)`, toggles for `今日待办小部件` / `日历小部件` / `习惯打卡小部件` / `番茄悬浮胶囊`, `开机自启`, `退出 DidaLike`. Left click calls `ensure_main_window`.
- `reminders.rs`:
  - Spawn background worker thread with `Arc<AtomicBool>` stop flag (cleanly stopped on `RunEvent::Exit`). Polls `ReminderScheduler::poll_due` every 15 seconds (skipping when running in headless test mode if `DIDA_DISABLE_BACKGROUND_DAEMONS=1`).
  - For `ReminderMode::Soft` -> `desktop_win::show_windows_toast` + `mark_fired`.
  - For `ReminderMode::Strong` -> store active alert payload in `AppState`, open/focus `"strong-alert"` window + emit `"dida://strong-alert"` + `mark_fired`.
  - For `ReminderMode::Ongoing` -> update tray tooltip with active ongoing schedule count/title + `mark_fired`.
- Register `tauri-plugin-global-shortcut` in `lib.rs` with `Ctrl+Alt+Space` calling `toggle_quick_capture` (gracefully log warning instead of panicking if another app holds the hotkey!).
- Add `capabilities/widgets.json` covering all secondary window labels.
- Add typed wrappers in `apps/app/src/lib/api.ts`.

- [ ] **Step 4: Run Rust tests & TS typecheck to verify GREEN and commit**

Run:
- `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test --workspace`
- `cd apps/app && npx tsc --noEmit`
Expected: PASS (0 failures, 0 TS errors).

```bash
git add Cargo.lock apps/app/src-tauri apps/app/src/lib/api.ts
git commit -m "feat(app): add Windows tray, close-to-tray release, Win32 desktop widgets, global hotkey, and local reminders"
```

---

### Task 7: Lightweight Multi-Entry `widget.html` — Desktop Widgets (`Today`/`Calendar`/`Habits`), Floating Pomodoro Capsule, Quick-Capture Bar & Strong Alarm Window

**Files:**
- Create: `apps/app/widget.html`
- Create: `apps/app/src/widget-main.tsx`
- Create: `apps/app/src/widgets/WidgetShell.tsx`
- Create: `apps/app/src/widgets/TodayWidget.tsx`
- Create: `apps/app/src/widgets/CalendarWidget.tsx`
- Create: `apps/app/src/widgets/HabitsWidget.tsx`
- Create: `apps/app/src/widgets/PomodoroCapsule.tsx`
- Create: `apps/app/src/widgets/QuickCaptureBar.tsx`
- Create: `apps/app/src/widgets/StrongAlertWindow.tsx`
- Create: `apps/app/src/widgets/__tests__/Widgets.test.tsx`
- Modify: `apps/app/vite.config.ts` (multi-entry `rollupOptions.input: { main: "index.html", widget: "widget.html" }`)
- Modify: `apps/app/src/stores/focusStore.ts` (broadcast & listen to `dida://focus-sync` so main window & floating capsule stay 100% in sync!)
- Modify: `apps/app/src-tauri/src/lib.rs` (extend `custom_protocol_embeds_frontend_index_html` to ALSO verify `widget.html` is embedded!)

**Interfaces:**
- Consumes: Task 6 Tauri commands & events (`quick_capture_parse`, `quick_capture_submit`, `widget_set_locked`, `widget_save_geometry`, `reminder_snooze`, `reminder_dismiss`, `focus_runtime_get`, `focus_runtime_sync`, `dida://data-changed`, `dida://focus-sync`, `dida://strong-alert`).
- Produces:
  - Dedicated lightweight bundle `apps/app/dist/widget.html` routing by `?kind=today|calendar|habits|capsule|quick-capture|alert`.

- [ ] **Step 1: Write failing Vitest tests in `apps/app/src/widgets/__tests__/Widgets.test.tsx`**

Tests:
- `TodayWidget renders today tasks, checks off directly, and quick-adds via Chinese NLP`
- `QuickCaptureBar live-parses Chinese phrase into preview chips and submits on Enter`
- `PomodoroCapsule mirrors running focus state, switches countdown/countup mode, and finishes session`
- `StrongAlertWindow displays reminder details and triggers complete, snooze 10m, and dismiss actions`

- [ ] **Step 2: Run Vitest to verify RED**

Run in `apps/app`: `npx vitest run src/widgets/__tests__/Widgets.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Configure Vite multi-page build and implement `widget.html` + all 6 lightweight widget views**

- `vite.config.ts`: add `build: { rollupOptions: { input: { main: resolve(__dirname, "index.html"), widget: resolve(__dirname, "widget.html") } } }`.
- `widget-main.tsx`: loads `index.css` + `useThemeStore.loadAppearance()` (syncing theme CSS tokens to every widget automatically), wraps in `<MotionConfig reducedMotion="user">`, renders the requested `?kind=` component without importing heavy main-app views (`TaskDetailDrawer`, `EisenhowerView`, `SettingsAppearanceModal`, `WeekTimeline`).
- `WidgetShell.tsx`: shared frosted minimal frame with `data-tauri-drag-region` header (disabled when `locked`), lock/unlock button (`widget_set_locked`), refresh button, close button, and debounced window position/size persistence (`widget_save_geometry`).
- `TodayWidget.tsx`: lists today & overdue todo tasks, `AnimatedCheckbox` direct complete, `PriorityPicker`, inline `+` quick-add calling `quick_capture_submit`, auto-refreshes on `dida://data-changed`.
- `CalendarWidget.tsx`: compact Month grid with event indicator dots + selected-day mini list, toggleable to 7-day compact Week strip.
- `HabitsWidget.tsx`: groups today's habits with one-click elastic check-in pills and circular daily completion progress ring.
- `PomodoroCapsule.tsx`: ultra-compact frosted pill (`320x64` draggable, always-on-top) showing bound task title, live ticking timer (`tabular-nums`), mode switch (`倒计时`/`心流`), start/finish buttons synced live with main window via `focus_runtime_get` / `focus_runtime_sync` + `dida://focus-sync`.
- `QuickCaptureBar.tsx`: Spotlight-style bar with debounced `quick_capture_parse` preview chips (`日期`、`时间段`、`优先级`、`#标签`), Enter -> `quick_capture_submit` + close/hide window, Escape -> hide window.
- `StrongAlertWindow.tsx`: high-contrast pulsing alarm card with Web Audio gentle repeating bell chime (stops immediately on action/unmount, safe fallback when `AudioContext` unavailable in jsdom), buttons: `完成任务`, `推迟 10 分钟`, `推迟 30 分钟`, `关闭提醒`.
- Update `custom_protocol_tests` in `apps/app/src-tauri/src/lib.rs` to assert BOTH `index.html` and `widget.html` are embedded!

- [ ] **Step 4: Run Vite build, Vitest, and Rust tests to verify GREEN and commit**

Run:
- `cd apps/app && npx tsc --noEmit && npx vitest run && npm run build`
- `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test -p dida-app --features custom-protocol`
Expected: PASS (`index.html` and `widget.html` both embedded and tested).

```bash
git add apps/app
git commit -m "feat(app): add lightweight multi-entry desktop widgets, floating capsule, quick-capture, and strong alert window"
```

---

### Task 8: Settings Hub (Desktop Widgets, Reminders & Data Import/Export), Pomodoro Capsule Trigger, `SKILL.md` Update & Full Verification

**Files:**
- Modify: `apps/app/src/components/SettingsAppearanceModal.tsx` (add clean top tabs: `桌面与提醒` | `导入与备份` | `外观`, preserving all existing appearance controls & tests intact!)
- Modify: `apps/app/src/components/PomodoroView.tsx` (add "悬浮胶囊" launch button in header)
- Modify: `apps/app/src/components/Sidebar.tsx` (rename settings button title/tooltip cleanly to "设置中心" while keeping `aria-label="外观设置"` or adding clean accessible label compatible with existing tests!)
- Modify: `apps/app/src/components/__tests__/HabitsAndPomodoro.test.tsx` (add test for Settings Hub Desktop/Widgets tab & Import/Backup tab while keeping existing appearance studio tests green!)
- Modify: `skills/dida-agent/SKILL.md` (document `dida tags`, `dida import ticktick|ics`, `dida backup export|restore`)

**Interfaces:**
- Consumes: All Task 6 & Task 7 Tauri commands (`widget_list_state`, `widget_toggle`, `widget_set_locked`, `autostart_get`, `autostart_set`, `quick_capture_toggle`, `reminder_test`, `import_ticktick_csv_preview`, `import_ticktick_csv`, `import_ics_preview`, `import_ics`, `backup_export_json`, `backup_import_json`).
- Produces: Complete user-facing desktop control & migration workflow inside Settings Hub + updated Agent skill doc.

- [ ] **Step 1: Write failing Vitest tests for Settings Hub M2 tabs (`桌面与提醒` & `导入与备份`) and Pomodoro capsule button**

Tests in `HabitsAndPomodoro.test.tsx`:
- `SettingsAppearanceModal switches to 桌面与提醒 tab to toggle widgets, autostart, and test reminders`
- `SettingsAppearanceModal switches to 导入与备份 tab to preview/import TickTick CSV, ICS, and export/restore JSON backup`
- `PomodoroView header button launches floating capsule widget`

- [ ] **Step 2: Run Vitest to verify RED**

Run in `apps/app`: `npx vitest run src/components/__tests__/HabitsAndPomodoro.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Implement Settings Hub tabs, Pomodoro capsule button, and update `SKILL.md`**

- Keep the default tab of `SettingsAppearanceModal` as `"appearance"` (so all existing M1 tests pass untouched!) with a crisp `layoutId` 3-tab header (`外观` | `桌面与提醒` | `导入与备份`).
- `桌面与提醒` tab: cards for `今日待办小部件`, `日历小部件`, `习惯打卡小部件`, `番茄悬浮胶囊` (open/close toggle + lock position switch), `全局快添 (Ctrl+Alt+Space)` button, `开机自动启动` switch, and `测试轻提醒` / `测试强提醒` verification buttons.
- `导入与备份` tab:
  - TickTick CSV file picker -> calls `importTicktickCsvPreview` -> shows preview counts (`清单数 / 任务数 / 子任务数 / 潜在重复`) -> `确认导入` button -> refreshes `appStore`.
  - `.ics` file picker + target list selector -> calls `importIcsPreview` -> `确认导入` button -> refreshes `appStore`.
  - Full JSON Backup: `导出完整备份 (.json)` download + file picker with `合并导入` / `覆盖恢复` buttons.
- `PomodoroView.tsx`: add a compact `悬浮胶囊` button in the header calling `api.widgetToggle("capsule", true)`.
- `skills/dida-agent/SKILL.md`: document `dida tags`, `dida import ticktick`, `dida import ics`, `dida backup export`, and `dida backup restore`.

- [ ] **Step 4: Run full workspace tests, frontend build, and standalone release verification, then commit**

Run:
- `cd apps/app && npx tsc --noEmit && npx vitest run && npm run build`
- `$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\Develop\mingw64\bin;$env:PATH"; cargo test --workspace && cargo test -p dida-app --features custom-protocol`
Expected: ALL tests pass (0 failures, 0 TS errors).

```bash
git add apps/app skills/dida-agent/SKILL.md
git commit -m "feat(app,skills): add desktop widgets and data import/backup tabs in settings hub"
```
