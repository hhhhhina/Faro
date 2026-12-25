# DidaLike M1 (Core Engine + Agent CLI + Windows Main App) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver Milestone 1 of DidaLike — the shared sync-ready Rust core engine (`dida-core`), the standalone AI Agent CLI (`dida` + `SKILL.md`), and the Tauri v2 Windows Main App with all core views, Plan-vs-Actual Pomodoro, independent Habits, and translucent visual customization.

**Architecture:** A Cargo workspace (`crates/dida-core`, `crates/dida-cli`) shares one local-first SQLite WAL database (with `UUIDv7` keys, `sync_ops` journal, and soft-delete tombstones ready for M3 sync) and one domain engine across the Windows Tauri v2 shell (`apps/app/src-tauri`) and the native `dida` CLI. When the Windows app is running, `dida` writes through a token-authenticated localhost HTTP IPC endpoint so the React/TypeScript UI refreshes immediately via `dida://data-changed`; when the GUI is closed, `dida` seamlessly falls back to direct SQLite WAL access.

**Tech Stack:** Rust (`rusqlite` with `bundled`, `uuid` v7, `chrono` + `chrono-tz`, `serde`/`serde_json`, `clap`, `axum`/`tiny_http`, `tyme4rs`), Tauri v2, React 19 + TypeScript + Vite, Tailwind CSS + Zustand, Vitest.

**Spec:** `docs/superpowers/specs/2026-12-25-didalike-design.md`

> **Scope Decomposition Note:** The approved spec spans 4 milestones (M1–M4). This plan covers **M1** end-to-end so it produces immediately usable, independently verified software (Core + Agent CLI + Windows Main App). M2 (Windows wallpaper widgets, floating Pomodoro capsule, tray/alarms, TickTick CSV/`.ics` import), M3 (LAN + WebDAV sync), and M4 (HyperOS Android + Kotlin native widgets/alarms) will each get their own dedicated plan after M1 ships.

## Global Constraints

- **No VPN dependency:** Every core path (toolchain setup via official/CN mirrors, local DB, lunar/holiday calculation, CLI, GUI) must operate 100% offline/no-VPN in mainland China.
- **Git engineering hygiene:** Clean atomic git commits per task on `main`; `.gitignore` excludes `/target`, `node_modules/`, build outputs, local `.db`/`.sqlite*`, and secret tokens (`ipc-token`, `vault.key`).
- **Project / CLI names:** App name `DidaLike`, CLI binary `dida`.
- **Platform baseline:** Windows 10/11 x64 with existing WebView2 (`159.0.4402.78`); local Rust + MSVC Build Tools installed in M1 (Android SDK deferred to M4).
- **ID & timestamp standard:** All primary keys are `UUIDv7` strings; timestamps are UTC epoch milliseconds (`i64`) plus floating `YYYY-MM-DD` strings for all-day/recurring dates and IANA timezone strings.
- **Sync-ready persistence:** Every mutating core transaction writes both state tables and a `sync_ops` journal entry (`op_id`, `device_id`, `entity_type`, `entity_id`, `patch_json`, `hlc_ts`) and uses `deleted_at` soft-delete tombstones so M3 plugs in without destructive schema migrations.
- **Data isolation rules:** Habits are strictly isolated from Tasks (never appear in Inbox/Today/Eisenhower, never accumulate red overdue badges). Subtasks are first-class self-referencing `tasks` (`parent_task_id`), supporting independent dates, reminders, priority, tags, and Pomodoro binding.
- **Appearance boundaries:** Portable theme tokens (`theme.json`: presets, accent, corner radius, font scale, density, module visibility) are strictly separated from device-local appearance (background image path, widget opacity/blur/bounds).

## Review Focus

1. **Circular nested subtasks & parent deletion:** Re-parenting a task under its own descendant (`A -> B -> A`) must return a validation error instead of looping infinitely, and soft-deleting a parent task must cleanly handle its nested subtasks without leaving orphaned invisible dated items (tested in Task 2).
2. **Chinese lunar edge cases, statutory makeup workdays & idempotent recurrence completion:** Lunar leap months (e.g., 2025 闰六月) must not double-trigger by default, short lunar months without a 30th day must clamp to day 29, `CN_WORKDAY` must include Saturday/Sunday makeup workdays (`调休补班`) and skip official holidays, and completing the same `(task_id, occurrence_key)` twice must be strictly idempotent without double-advancing (tested in Task 3).
3. **Cross-midnight focus sessions & non-overdue missed habits:** A focus session spanning midnight (`23:40 -> 00:25`) must appear accurately on both days' timelines without negative duration, and a habit missed yesterday must never surface as an overdue item today (tested in Task 4).
4. **Back-to-back non-conflicts, strict batch rollback & single-use undo:** Adjacent schedules (`09:00-10:00` and `10:00-11:00`) must produce zero conflict while partial overlaps report conflict; `batch --strict` must roll back the entire SQLite transaction on any conflict; calling `undo` twice on the same `batch_id` must return an already-undone error cleanly (tested in Task 5).
5. **Stale GUI IPC recovery & UTF-8 Chinese stdin batching:** When `%APPDATA%/DidaLike/ipc.json` points to a dead PID or closed port, `dida` must fall back to direct SQLite WAL within 150ms without failing, and `dida batch --stdin --json` must round-trip Chinese titles/notes and undo cleanly (tested in Task 7).

---

## File Structure

```text
d:\didalike\
├── Cargo.toml                                      # Cargo workspace root
├── crates/
│   ├── dida-core/
│   │   ├── Cargo.toml                              # Core dependencies (rusqlite, uuid, chrono, tyme4rs, serde)
│   │   ├── data/cn_holidays.json                   # Bundled 2025–2027 China State Council holidays & makeup workdays
│   │   └── src/
│   │       ├── lib.rs                              # Public crate facade re-exporting DB, repos, engines, models
│   │       ├── error.rs                            # Typed DidaError enum (Validation, NotFound, Conflict, Db, AlreadyUndone)
│   │       ├── db.rs                               # DidaDb wrapper (WAL, foreign_keys, migrations, HLC + sync_ops helper)
│   │       ├── migrations/0001_init.sql            # Full M1–M3 sync-ready SQLite schema
│   │       ├── models.rs                           # Core DTOs/structs (Task, List, Tag, Reminder, Habit, FocusSession, etc.)
│   │       ├── eisenhower.rs                       # Quadrant derivation + drag override helper
│   │       ├── theme.rs                            # ThemeConfig (5 presets + JSON import/export) & LocalAppearanceConfig
│   │       ├── repo/
│   │       │   ├── mod.rs                          # Repo exports
│   │       │   ├── lists.rs                        # Lists & 1-level folders CRUD
│   │       │   ├── tasks.rs                        # Nested Tasks, Tags, Reminders CRUD & Smart Views
│   │       │   ├── habits.rs                       # Isolated Habits & daily check-in logs
│   │       │   └── focus.rs                        # Plan-vs-Actual FocusSession lifecycle & stats
│   │       ├── recurrence/
│   │       │   ├── mod.rs                          # RecurrenceRule & RecurrenceEngine facade
│   │       │   ├── lunar.rs                        # Chinese lunar conversion & leap/short-month rules
│   │       │   ├── cn_holidays.rs                  # China statutory workday/holiday table + Mon-Fri fallback
│   │       │   └── projector.rs                    # Range projection, occurrence exceptions & idempotent completion
│   │       ├── planning/
│   │       │   ├── mod.rs                          # PlanningEngine facade & calendar range query
│   │       │   ├── free_slots.rs                   # Free-slot calculator over projected schedules
│   │       │   ├── conflicts.rs                    # Time-overlap conflict detector
│   │       │   └── batch.rs                        # Atomic batch execution (dry-run/strict) & batch_undo_logs rollback
│   │       └── ipc_protocol.rs                     # Shared CLI <-> GUI localhost IPC request/envelope DTOs
│   └── dida-cli/
│       ├── Cargo.toml                              # CLI dependencies (dida-core, clap, ureq, serde_json)
│       └── src/
│           ├── main.rs                             # Entrypoint, CLI arg dispatch, exit codes
│           ├── commands.rs                         # Subcommand handlers mapping to IPC or dida-core
│           ├── ipc_client.rs                       # Localhost IPC probe (100ms timeout) + WAL fallback
│           └── output.rs                           # Standard JSON envelope & human table formatter
├── skills/
│   └── dida-agent/
│       └── SKILL.md                                # AI Agent guide for driving `dida` CLI safely
└── apps/
    └── app/
        ├── package.json                            # React 19, Vite, Tailwind, Zustand, Lucide, Vitest
        ├── vite.config.ts                          # Vite + Vitest config
        ├── tsconfig.json                           # Strict TypeScript config
        ├── index.html                              # App entry HTML
        ├── src-tauri/
        │   ├── Cargo.toml                          # Tauri v2 + dida-core + tiny_http/axum IPC server
        │   ├── tauri.conf.json                     # Tauri v2 Windows window/transparency config
        │   └── src/
        │       ├── main.rs                         # Windows subsystem entrypoint
        │       ├── lib.rs                          # AppState init, IPC server boot, Tauri plugin/command registration
        │       ├── commands.rs                     # Tauri commands bridging frontend <-> dida-core
        │       └── ipc_server.rs                   # Local 127.0.0.1 token-auth HTTP server emitting `dida://data-changed`
        └── src/
            ├── main.tsx                            # React root mount
            ├── App.tsx                             # Main translucent layout, view router, `dida://data-changed` listener
            ├── styles/tokens.css                   # Translucent glassmorphism CSS variables & preset themes
            ├── lib/api.ts                          # Typed Tauri `invoke` wrapper
            ├── stores/
            │   ├── appStore.ts                     # Tasks, lists, calendar, habits, focus, undo history state
            │   └── themeStore.ts                   # ThemeConfig + LocalAppearanceConfig + CSS var applier
            └── components/
                ├── Sidebar.tsx                     # Navigation + custom lists + hideable module entries
                ├── TaskListView.tsx                # Inbox/Today/7-Days/List/Completed/Trash + expandable nested subtasks
                ├── TaskDetailDrawer.tsx            # Full task/recurrence/multi-reminder/Markdown editor
                ├── EisenhowerView.tsx              # 2x2 Matrix with drag-and-drop quadrant reassignment
                ├── UndoHistoryDrawer.tsx           # Agent/CLI batch history + 1-click undo
                ├── HabitsView.tsx                  # Isolated 早/中/晚/全天 routine board + streak view
                ├── PomodoroView.tsx                # Countdown/Count-up flow timer bound to tasks + stats
                ├── SettingsAppearanceModal.tsx     # Visual Theme Studio + module toggles + theme.json export/import
                └── calendar/
                    ├── CalendarView.tsx            # Day / Week / Month switcher + Planned-vs-Actual & Habit strip toggles
                    ├── WeekTimeline.tsx            # 24h drag-to-schedule grid + Planned vs Actual focus overlay
                    ├── MonthGrid.tsx               # Month overview grid with lunar labels & day popover
                    └── HabitStrip.tsx              # Lightweight toggleable calendar habit check-in strip
```

---

### Task 1: Toolchain Readiness, Cargo Workspace & Sync-Ready SQLite Foundation

**Files:**
- Create: `Cargo.toml`
- Create: `crates/dida-core/Cargo.toml`
- Create: `crates/dida-core/src/lib.rs`
- Create: `crates/dida-core/src/error.rs`
- Create: `crates/dida-core/src/db.rs`
- Create: `crates/dida-core/src/migrations/0001_init.sql`

**Interfaces:**
- Consumes: none (foundation task)
- Produces:
  - `pub enum DidaError { Validation(String), NotFound(String), Conflict(Vec<ConflictInfo>), AlreadyUndone(String), Db(rusqlite::Error), Io(std::io::Error) }`
  - `pub type Result<T> = std::result::Result<T, DidaError>;`
  - `pub struct DidaDb` with `DidaDb::open(path: &Path) -> Result<Self>`, `DidaDb::open_in_memory() -> Result<Self>`, `DidaDb::device_id(&self) -> &str`, `DidaDb::next_hlc(&self) -> i64`, `DidaDb::record_sync_op(tx: &Transaction, device_id: &str, hlc_ts: i64, entity_type: &str, entity_id: &str, patch_json: &str) -> Result<()>`

- [ ] **Step 1: Verify or install Rust + MSVC C++ Build Tools (no-VPN mirrors)**

Check `rustc --version` and `where.exe link.exe`. If missing, install MSVC Build Tools via `winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"` and Rustup using China mirror env vars (`RUSTUP_DIST_SERVER=https://rsproxy.cn`, `RUSTUP_UPDATE_ROOT=https://rsproxy.cn/rustup`), plus configure `%USERPROFILE%\.cargo\config.toml` with `rsproxy-sparse` if direct crates.io is slow.

Run: `rustc --version && cargo --version`
Expected: Prints stable `rustc` and `cargo` versions with exit code 0.

- [ ] **Step 2: Scaffold Cargo workspace and `dida-core` crate manifest**

Create root `Cargo.toml` with `members = ["crates/dida-core"]` (later tasks add `dida-cli` and `apps/app/src-tauri`) and `crates/dida-core/Cargo.toml` depending on `rusqlite = { version = "0.32", features = ["bundled"] }`, `uuid = { version = "1", features = ["v7", "serde"] }`, `chrono = { version = "0.4", features = ["serde"] }`, `chrono-tz = "0.10"`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `thiserror = "2"`, `tyme4rs = "1"`.

- [ ] **Step 3: Write failing database migration & WAL/sync-op unit tests in `crates/dida-core/src/db.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_file_db_with_wal_foreign_keys_and_all_tables() {
        let dir = std::env::temp_dir().join(format!("dida-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("dida.db");
        let db = DidaDb::open(&db_path).unwrap();
        assert_eq!(db.journal_mode().unwrap().to_lowercase(), "wal");
        assert!(db.foreign_keys_enabled().unwrap());
        for table in [
            "list_folders", "lists", "tasks", "tags", "task_tags",
            "task_reminders", "task_occurrences", "habits", "habit_logs",
            "focus_sessions", "batch_undo_logs", "sync_ops", "app_meta",
        ] {
            assert!(db.table_exists(table).unwrap(), "missing table {table}");
        }
        // Re-opening runs migrations idempotently and preserves device_id
        let dev1 = db.device_id().to_string();
        drop(db);
        let db2 = DidaDb::open(&db_path).unwrap();
        assert_eq!(db2.device_id(), dev1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hlc_is_strictly_monotonic_and_sync_op_records_in_tx() {
        let db = DidaDb::open_in_memory().unwrap();
        let t1 = db.next_hlc();
        let t2 = db.next_hlc();
        assert!(t2 > t1);
    }
}
```

- [ ] **Step 4: Run test to verify it fails**

Run: `cargo test -p dida-core db::tests`
Expected: FAIL because `DidaDb` and `0001_init.sql` are not yet implemented.

- [ ] **Step 5: Implement `error.rs`, `migrations/0001_init.sql`, `db.rs`, and `lib.rs`**

In `0001_init.sql`, define all 13 tables with `UUIDv7` `TEXT PRIMARY KEY`, `deleted_at INTEGER`, `created_at INTEGER NOT NULL`, `updated_at INTEGER NOT NULL`, self-referencing `tasks(parent_task_id)` + `root_task_id` + `depth`, composite primary keys `(task_id, occurrence_key)` on `task_occurrences` and `(habit_id, log_date)` on `habit_logs`, and `sync_ops(op_id TEXT PRIMARY KEY, device_id TEXT NOT NULL, entity_type TEXT NOT NULL, entity_id TEXT NOT NULL, patch_json TEXT NOT NULL, hlc_ts INTEGER NOT NULL)`. In `db.rs`, set `PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;`, run `0001_init.sql` idempotently via `schema_version` in `app_meta`, and initialize a persistent `device_id` (`UUIDv7`).

- [ ] **Step 6: Run tests to verify pass**

Run: `cargo test -p dida-core db::tests`
Expected: PASS (2 tests passed).

- [ ] **Step 7: Commit**

```bash
git add Cargo.toml Cargo.lock crates/dida-core
git commit -m "feat(core): bootstrap Cargo workspace and sync-ready SQLite schema"
```

---

### Task 2: Domain Models, Lists, Nested Tasks, Multi-Reminders & Eisenhower Projection

**Files:**
- Create: `crates/dida-core/src/models.rs`
- Create: `crates/dida-core/src/repo/mod.rs`
- Create: `crates/dida-core/src/repo/lists.rs`
- Create: `crates/dida-core/src/repo/tasks.rs`
- Create: `crates/dida-core/src/eisenhower.rs`
- Modify: `crates/dida-core/src/lib.rs`

**Interfaces:**
- Consumes: `DidaDb` (`db.rs`), `DidaError` (`error.rs`)
- Produces:
  - `pub enum Priority { None = 0, Low = 1, Medium = 2, High = 3 }`
  - `pub enum TaskStatus { Todo, Done, Deleted }`
  - `pub enum ReminderMode { Soft, Strong, Ongoing }`
  - `pub enum Quadrant { Q1ImportantUrgent = 1, Q2ImportantNotUrgent = 2, Q3NotImportantUrgent = 3, Q4Neither = 4 }`
  - `pub struct Task`, `pub struct CreateTaskInput`, `pub struct UpdateTaskInput`, `pub struct TaskReminderInput`, `pub struct List`, `pub struct ListFolder`, `pub struct TaskFilter`
  - `ListRepo::create_folder / create_list / list_all / update_list / delete_list`
  - `TaskRepo::create(&DidaDb, CreateTaskInput) -> Result<Task>`
  - `TaskRepo::update(&DidaDb, id: &str, UpdateTaskInput) -> Result<Task>`
  - `TaskRepo::get(&DidaDb, id: &str) -> Result<Task>`
  - `TaskRepo::list(&DidaDb, TaskFilter) -> Result<Vec<Task>>`
  - `TaskRepo::complete(&DidaDb, id: &str) -> Result<Task>`
  - `TaskRepo::soft_delete(&DidaDb, id: &str) -> Result<()>` (cascades soft-delete to descendant subtasks in one transaction)
  - `TaskRepo::restore(&DidaDb, id: &str) -> Result<()>`
  - `compute_quadrant(task: &Task, now_ms: i64, tz: &str) -> Quadrant`

- [ ] **Step 1: Write failing tests for nested tasks, circular re-parenting, reminders & Eisenhower mapping**

Include tests in `crates/dida-core/src/repo/tasks.rs` and `eisenhower.rs`:
```rust
#[test]
fn nested_subtask_has_independent_schedule_and_blocks_circular_reparent() {
    let db = DidaDb::open_in_memory().unwrap();
    let parent = TaskRepo::create(&db, CreateTaskInput::title("Launch v1")).unwrap();
    let child = TaskRepo::create(&db, CreateTaskInput {
        title: "Write docs".into(),
        parent_task_id: Some(parent.id.clone()),
        start_date: Some("2026-12-26".into()),
        priority: Priority::High,
        reminders: vec![
            TaskReminderInput { offset_minutes: Some(-60), fixed_time: None, mode: ReminderMode::Soft },
            TaskReminderInput { offset_minutes: Some(0), fixed_time: None, mode: ReminderMode::Strong },
        ],
        ..Default::default()
    }).unwrap();
    assert_eq!(child.depth, 1);
    assert_eq!(child.root_task_id.as_deref(), Some(parent.id.as_str()));
    assert_eq!(child.reminders.len(), 2);

    // Review Focus #1: circular re-parenting A -> B -> A must fail
    let err = TaskRepo::update(&db, &parent.id, UpdateTaskInput {
        parent_task_id: Some(Some(child.id.clone())),
        ..Default::default()
    }).unwrap_err();
    assert!(matches!(err, DidaError::Validation(_)));

    // Review Focus #1: deleting parent cascades soft-delete to child so no orphan remains in Today
    TaskRepo::soft_delete(&db, &parent.id).unwrap();
    assert!(TaskRepo::list(&db, TaskFilter::today("2026-12-26")).unwrap().is_empty());
}

#[test]
fn eisenhower_derives_from_priority_urgency_and_respects_override() {
    // High priority + due today -> Q1; Medium + no date -> Q2; Low + #紧急 tag -> Q3; override -> exact quadrant
}
```

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p dida-core repo::tasks eisenhower`
Expected: FAIL with unresolved imports.

- [ ] **Step 3: Implement `models.rs`, `repo/lists.rs`, `repo/tasks.rs`, and `eisenhower.rs`**

Implement transactional CRUD recording `sync_ops` on every write. Enforce cycle check by walking `parent_task_id` ancestors before updating `parent_task_id`, recomputing `root_task_id` and `depth` for the moved subtree. Cascade `deleted_at` to all descendants on `soft_delete` (and restore matching descendants on `restore`). Support all-day default reminder fallback (`09:00`) when a task has `is_all_day = true` and `fixed_time = None`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p dida-core`
Expected: PASS (all DB, list, nested task, reminder, and Eisenhower tests green).

- [ ] **Step 5: Commit**

```bash
git add crates/dida-core/src
git commit -m "feat(core): add lists, nested tasks, reminders, and Eisenhower mapping"
```

---

### Task 3: Full Recurrence Engine (Solar, Lunar, China Workdays, After-Completion & Deterministic Occurrences)

**Files:**
- Create: `crates/dida-core/data/cn_holidays.json`
- Create: `crates/dida-core/src/recurrence/mod.rs`
- Create: `crates/dida-core/src/recurrence/lunar.rs`
- Create: `crates/dida-core/src/recurrence/cn_holidays.rs`
- Create: `crates/dida-core/src/recurrence/projector.rs`
- Modify: `crates/dida-core/src/lib.rs`

**Interfaces:**
- Consumes: `DidaDb`, `Task`, `DidaError`
- Produces:
  - `pub enum MonthlyMode { DayOfMonth(u8), NthWeekday { nth: i8, weekday: u8 } }`
  - `pub enum RecurrenceRule { Daily { interval: u32 }, Weekly { interval: u32, weekdays: Vec<u8> }, Monthly { interval: u32, mode: MonthlyMode }, Yearly { interval: u32, month: u8, day: u8 }, LunarYearly { month: u8, day: u8, repeat_leap_month: bool, clamp_short_month: bool }, LunarMonthly { day: u8, clamp_short_month: bool }, CnWorkday, CnHoliday, AfterCompletion { interval_days: u32 } }`
  - `pub struct HolidayCalendar` with `HolidayCalendar::bundled() -> Self`, `HolidayCalendar::load_with_override(path: &Path) -> Result<Self>`, `HolidayCalendar::is_cn_workday(&self, date: NaiveDate) -> bool`
  - `pub struct ProjectedOccurrence { pub task_id: String, pub occurrence_key: String, pub start_date: NaiveDate, pub start_at: Option<i64>, pub end_at: Option<i64>, pub status: OccurrenceStatus, pub is_virtual: bool }`
  - `RecurrenceEngine::project_occurrences(db: &DidaDb, task: &Task, from: NaiveDate, to: NaiveDate, cal: &HolidayCalendar) -> Result<Vec<ProjectedOccurrence>>`
  - `RecurrenceEngine::complete_occurrence(db: &DidaDb, task_id: &str, occurrence_key: &str, completed_at_ms: i64) -> Result<OccurrenceCompletionResult>`
  - `RecurrenceEngine::skip_occurrence(db: &DidaDb, task_id: &str, occurrence_key: &str) -> Result<()>`
  - `RecurrenceEngine::override_occurrence(db: &DidaDb, task_id: &str, occurrence_key: &str, new_start_at: Option<i64>, new_end_at: Option<i64>, new_start_date: Option<String>) -> Result<()>`

- [ ] **Step 1: Populate `crates/dida-core/data/cn_holidays.json`**

Include official 2025–2027 China State Council holidays (`holidays: ["YYYY-MM-DD", ...]`) and makeup workdays (`makeup_workdays: ["YYYY-MM-DD", ...]`), structured by year (`"2025": { ... }, "2026": { ... }, "2027": { ... }`) so `HolidayCalendar` covers current + next year and falls back cleanly to Mon–Fri when a future year key is absent.

- [ ] **Step 2: Write failing tests covering solar, lunar leap/short-month, CN makeup workdays, unchecked future projection & idempotent completion**

```rust
#[test]
fn lunar_leap_month_and_short_month_clamping() {
    // Review Focus #2: 2025 has 闰六月; repeat_leap_month=false emits only regular 6th month once.
    // Short lunar month with 29 days: LunarYearly(month, 30, clamp_short_month=true) resolves to 29th.
}

#[test]
fn cn_workday_includes_makeup_saturday_and_skips_national_holiday() {
    let cal = HolidayCalendar::bundled();
    // Verify a known 2026 official holiday returns false and a known makeup weekend returns true.
    // Verify unpublished year 2035 falls back to Mon-Fri.
    assert!(cal.is_cn_workday(NaiveDate::from_ymd_opt(2035, 1, 3).unwrap())); // Wed
    assert!(!cal.is_cn_workday(NaiveDate::from_ymd_opt(2035, 1, 6).unwrap())); // Sat
}

#[test]
fn fixed_recurrence_projects_future_even_when_past_unchecked_and_completion_is_idempotent() {
    // Weekly Monday task starting 2026-12-07; never completed on 12-07 -> projection for 12-01..12-28 still includes 12-14, 12-21, 12-28!
    // Review Focus #2: Calling complete_occurrence(id, "2026-12-14") twice writes one row and does not double-advance AfterCompletion.
}

#[test]
fn after_completion_advances_from_actual_completion_date() {
    // AfterCompletion { interval_days: 14 } completed on 2026-12-10 -> next start_date is 2026-12-24.
}
```

- [ ] **Step 3: Run tests to verify failure**

Run: `cargo test -p dida-core recurrence`
Expected: FAIL because recurrence module does not exist yet.

- [ ] **Step 4: Implement `lunar.rs`, `cn_holidays.rs`, `projector.rs`, and `recurrence/mod.rs`**

Use `tyme4rs` in `lunar.rs` for exact 1900–2100 Chinese lunar↔solar conversion. Load bundled JSON via `include_str!("../../data/cn_holidays.json")` with optional override file path support (`HolidayCalendar::load_with_override`). In `projector.rs`, upsert `task_occurrences` on `(task_id, occurrence_key)` idempotently inside a transaction (checking existing `status == 'done'` before advancing `AFTER_COMPLETION` or resetting subtask cycle snapshots), and record `sync_ops`.

- [ ] **Step 5: Run tests to verify pass**

Run: `cargo test -p dida-core recurrence`
Expected: PASS (all recurrence, lunar, holiday, and idempotency tests green).

- [ ] **Step 6: Commit**

```bash
git add crates/dida-core/data crates/dida-core/src
git commit -m "feat(core): add solar, lunar, China workday, and idempotent recurrence engine"
```

---

### Task 4: Independent Habits & Plan-vs-Actual Pomodoro Engine

**Files:**
- Create: `crates/dida-core/src/repo/habits.rs`
- Create: `crates/dida-core/src/repo/focus.rs`
- Modify: `crates/dida-core/src/repo/mod.rs`
- Modify: `crates/dida-core/src/lib.rs`

**Interfaces:**
- Consumes: `DidaDb`, `DidaError`, `Task`
- Produces:
  - `pub enum HabitSection { Morning, Afternoon, Evening, Anytime }`
  - `pub enum HabitFrequency { Daily, Weekdays(Vec<u8>), TimesPerWeek(u8) }`
  - `pub struct Habit`, `pub struct HabitStatusItem { pub habit: Habit, pub today_count: u32, pub completed: bool, pub current_streak: u32 }`
  - `HabitRepo::create / list / update / archive / checkin(db, habit_id, date, delta) -> Result<HabitStatusItem> / status_for_date(db, date) -> Result<Vec<HabitStatusItem>>`
  - `pub enum FocusMode { Countdown, Countup }`
  - `pub struct FocusSession`, `pub struct FocusStats`
  - `FocusRepo::start(db, task_id: Option<&str>, title: &str, mode: FocusMode, started_at_ms: i64) -> Result<FocusSession>`
  - `FocusRepo::switch_mode(db, session_id: &str, mode: FocusMode) -> Result<FocusSession>`
  - `FocusRepo::finish(db, session_id: &str, ended_at_ms: i64, min_persist_sec: u32, note: Option<&str>) -> Result<Option<FocusSession>>`
  - `FocusRepo::list_range(db, from_ms: i64, to_ms: i64) -> Result<Vec<FocusSession>>` (includes sessions intersecting the range, e.g. cross-midnight!)
  - `FocusRepo::stats(db, from_ms: i64, to_ms: i64) -> Result<FocusStats>`

- [ ] **Step 1: Write failing tests for isolated habits & cross-midnight focus sessions**

```rust
#[test]
fn missed_habit_yesterday_never_shows_as_overdue_and_tracks_streak() {
    // Review Focus #3: Create morning habit, do not check in yesterday -> today's status has completed=false, streak=0, and TaskRepo::list(Today) is empty.
    // Check in today with target_count=2 (delta=1 twice) -> completed=true, streak=1.
}

#[test]
fn cross_midnight_focus_session_appears_on_both_days_and_filters_sub_minute_sessions() {
    // Review Focus #3: Session 2026-12-25 23:40 -> 2026-12-26 00:25 (2700s):
    // list_range for Dec 25 includes it; list_range for Dec 26 includes it; duration_sec == 2700.
    // Session lasting 30s with min_persist_sec=60 returns Ok(None) and is discarded.
}
```

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p dida-core repo::habits repo::focus`
Expected: FAIL with missing modules.

- [ ] **Step 3: Implement `repo/habits.rs` and `repo/focus.rs`**

In `habits.rs`, strictly query `habits`/`habit_logs` only; compute `current_streak` by walking scheduled dates backward from `date`. In `focus.rs`, implement interval-intersection query (`started_at < to_ms AND ended_at > from_ms`) so cross-midnight sessions slice cleanly into both days' timelines, and discard sessions shorter than `min_persist_sec` (default `60`). Record `sync_ops` on persisted mutations.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p dida-core repo::habits repo::focus`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/dida-core/src
git commit -m "feat(core): add isolated habits and Plan-vs-Actual focus session repos"
```

---

### Task 5: Planning Engine — Calendar Range, Free-Slots, Conflict Detection & Atomic Batch Undo

**Files:**
- Create: `crates/dida-core/src/planning/mod.rs`
- Create: `crates/dida-core/src/planning/free_slots.rs`
- Create: `crates/dida-core/src/planning/conflicts.rs`
- Create: `crates/dida-core/src/planning/batch.rs`
- Modify: `crates/dida-core/src/lib.rs`

**Interfaces:**
- Consumes: `DidaDb`, `TaskRepo`, `HabitRepo`, `FocusRepo`, `RecurrenceEngine`, `HolidayCalendar`
- Produces:
  - `pub struct CalendarRangeData { pub scheduled_items: Vec<ProjectedOccurrence>, pub all_day_items: Vec<ProjectedOccurrence>, pub focus_sessions: Vec<FocusSession>, pub habit_strips: BTreeMap<String, Vec<HabitStatusItem>> }`
  - `pub struct TimeSlot { pub start_at: i64, pub end_at: i64, pub duration_minutes: u32 }`
  - `pub struct ConflictInfo { pub existing_task_id: String, pub existing_title: String, pub overlap_start: i64, pub overlap_end: i64 }`
  - `pub enum BatchOp { Add(CreateTaskInput), Update { id: String, patch: UpdateTaskInput }, Done { id: String, occurrence_key: Option<String> }, Reschedule { id: String, start_at: Option<i64>, end_at: Option<i64>, start_date: Option<String> }, Delete { id: String } }`
  - `pub struct BatchResult { pub batch_id: Option<String>, pub dry_run: bool, pub applied_ids: Vec<String>, pub conflicts: Vec<ConflictInfo>, pub warnings: Vec<String> }`
  - `PlanningEngine::calendar_range(db, from: NaiveDate, to: NaiveDate, tz: &str, cal: &HolidayCalendar) -> Result<CalendarRangeData>`
  - `PlanningEngine::find_free_slots(db, from: NaiveDate, to: NaiveDate, work_start_hhmm: &str, work_end_hhmm: &str, min_minutes: u32, tz: &str, cal: &HolidayCalendar) -> Result<Vec<TimeSlot>>`
  - `PlanningEngine::detect_conflicts(db, start_at: i64, end_at: i64, exclude_task_id: Option<&str>, tz: &str, cal: &HolidayCalendar) -> Result<Vec<ConflictInfo>>`
  - `PlanningEngine::execute_batch(db, ops: Vec<BatchOp>, source: &str, summary: &str, dry_run: bool, strict: bool, tz: &str, cal: &HolidayCalendar) -> Result<BatchResult>`
  - `PlanningEngine::undo_batch(db, batch_id: Option<&str>) -> Result<UndoSummary>`
  - `PlanningEngine::list_undo_history(db, limit: u32) -> Result<Vec<BatchUndoEntry>>`

- [ ] **Step 1: Write failing tests for free-slots, boundary conflicts, strict batch rollback & batch undo**

```rust
#[test]
fn adjacent_slots_do_not_conflict_and_free_slots_subtract_recurring_blocks() {
    // Review Focus #4: Task A 09:00-10:00, Candidate B 10:00-11:00 -> 0 conflicts.
    // Candidate C 09:30-10:30 -> 1 conflict with overlap 09:30-10:00.
    // Free slots in 09:00-12:00 with Task A 09:00-10:00 & min_minutes=30 -> [10:00-12:00].
}

#[test]
fn batch_strict_rolls_back_all_ops_and_undo_is_single_use() {
    // Review Focus #4: Batch with [valid task, conflicting task] and strict=true returns Err(DidaError::Conflict) and leaves DB unchanged.
    // Batch with dry_run=true returns conflicts + preview and leaves DB unchanged.
    // Batch with strict=false commits atomically -> undo_batch(Some(&batch_id)) restores prior state -> second undo_batch returns Err(DidaError::AlreadyUndone).
}
```

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p dida-core planning`
Expected: FAIL with missing modules.

- [ ] **Step 3: Implement `free_slots.rs`, `conflicts.rs`, `batch.rs`, and `planning/mod.rs`**

Use half-open interval overlap (`a.start < b.end && b.start < a.end`) so back-to-back events never conflict. In `batch.rs`, run all `BatchOp`s inside a single SQLite `Transaction`, capture complete JSON snapshots of affected rows before and after, detect conflicts against both pre-existing projected schedules and earlier ops in the same batch, roll back on `dry_run` or `strict && !conflicts.is_empty()`, otherwise persist `batch_undo_logs` and commit. In `undo_batch`, restore `before_json` snapshots atomically inside one transaction, set `undone_at`, and emit compensating `sync_ops`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p dida-core planning`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/dida-core/src
git commit -m "feat(core): add calendar range, free-slots, conflict detection, and atomic batch undo"
```

---

### Task 6: Portable Theme Engine & Device-Local Appearance Config (`dida-core`)

**Files:**
- Create: `crates/dida-core/src/theme.rs`
- Modify: `crates/dida-core/src/lib.rs`

**Interfaces:**
- Consumes: `DidaDb`, `DidaError`
- Produces:
  - `pub struct ThemeConfig` (presets: `mist-light`, `obsidian-dark`, `sky-gray`, `warm-paper`, `sage-glass`; `color_mode`, `accent_color`, `corner_radius`, `font_scale`, `density`, `visible_modules`)
  - `pub struct LocalAppearanceConfig` (`background_image_path`, `background_blur_px`, `background_dim_opacity`, `window_opacity`, `widget_styles` — never exported into `theme.json`)
  - `ThemeConfig::presets() -> Vec<ThemePreset>` (exact 5 presets from spec)
  - `ThemeConfig::export_json(&self) -> String`
  - `ThemeConfig::import_json(raw: &str) -> Result<ThemeConfig>` (validates hex color, clamps `font_scale` to `0.85..=1.35`)
  - `ThemeRepo::load_theme(&DidaDb) / save_theme(&DidaDb, &ThemeConfig) / load_local_appearance(&DidaDb) / save_local_appearance(&DidaDb, &LocalAppearanceConfig)`

- [ ] **Step 1: Write failing tests for 5 presets, validation, clamping & local-config exclusion**

Test that `ThemeConfig::presets()` returns 5 presets matching spec names (`晨雾白`, `黑曜玻璃`, `晴空浅灰`, `暖纸护眼`, `森绿通透`), `export_json()` omits local background paths, and `import_json()` rejects invalid hex accent color while clamping out-of-range `font_scale`.

- [ ] **Step 2: Run test to verify failure**

Run: `cargo test -p dida-core theme`
Expected: FAIL.

- [ ] **Step 3: Implement `crates/dida-core/src/theme.rs`**

Persist serialized `theme_config` and `local_appearance_config` in `app_meta` (writing `sync_ops` only for portable theme metadata if desired, never for local background image paths).

- [ ] **Step 4: Run test to verify pass**

Run: `cargo test -p dida-core theme`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/dida-core/src
git commit -m "feat(core): add theme presets, JSON import/export, and local appearance config"
```

---

### Task 7: Native `dida` CLI, Local IPC Client & Agent `SKILL.md`

**Files:**
- Modify: `Cargo.toml` (add `"crates/dida-cli"` to workspace members)
- Create: `crates/dida-core/src/ipc_protocol.rs` (shared `IpcExecRequest`, `CliEnvelope<serde_json::Value>`)
- Modify: `crates/dida-core/src/lib.rs` (export `ipc_protocol`)
- Create: `crates/dida-cli/Cargo.toml`
- Create: `crates/dida-cli/src/main.rs`
- Create: `crates/dida-cli/src/commands.rs`
- Create: `crates/dida-cli/src/ipc_client.rs`
- Create: `crates/dida-cli/src/output.rs`
- Create: `skills/dida-agent/SKILL.md`

**Interfaces:**
- Consumes: `dida-core` (`DidaDb`, `TaskRepo`, `HabitRepo`, `FocusRepo`, `PlanningEngine`, `HolidayCalendar`), optional localhost IPC endpoint `http://127.0.0.1:<port>/v1/exec` with `Authorization: Bearer <token>` from `ipc.json`
- Produces:
  - Shared protocol DTOs in `dida_core::ipc_protocol`: `IpcExecRequest { args: Vec<String>, stdin_payload: Option<String> }` and `CliEnvelope<T> { ok: bool, data: Option<T>, conflicts: Vec<ConflictInfo>, warnings: Vec<String>, batch_id: Option<String>, error: Option<String> }`
  - Native executable `dida` (`--db <path>` override for tests, `--json` flag, exit code `0` on success / `2` on conflict or validation error / `1` on runtime error)
  - Subcommands: `agenda`, `list`, `show`, `free-slots`, `habits status`, `focus stats`, `add`, `update`, `done`, `reschedule`, `delete`, `batch (--file|--stdin) [--dry-run] [--strict]`, `undo [batch_id]`, `history`
  - Standard JSON envelope: `{ "ok": bool, "data": ..., "conflicts": [...], "warnings": [...], "batch_id": string|null, "error": string|null }`
  - `skills/dida-agent/SKILL.md` documenting exact CLI workflow for Antigravity / Gemini CLI.

- [ ] **Step 1: Write failing CLI integration tests (including stale IPC fallback & UTF-8 Chinese stdin batch + undo)**

Create `crates/dida-cli/tests/cli_integration.rs`:
```rust
#[test]
fn stale_ipc_file_falls_back_to_direct_sqlite_and_batch_undo_roundtrips_chinese() {
    // Review Focus #5: Write stale ipc.json pointing to closed localhost port (e.g. 127.0.0.1:19).
    // Run `dida batch --stdin --json` with UTF-8 Chinese title "周报复盘" & timeblock -> returns ok=true, batch_id != null in <1s.
    // Run `dida agenda --from 2026-12-25 --to 2026-12-26 --json` -> contains "周报复盘".
    // Run `dida undo <batch_id> --json` -> returns ok=true; subsequent agenda no longer contains "周报复盘".
}

#[test]
fn strict_conflict_exits_nonzero_with_structured_conflicts_envelope() {
    // Add 09:00-10:00, then `dida add ... 09:30-10:30 --strict --json` -> exit code 2, ok=false, conflicts.len()==1.
}
```

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p dida-cli`
Expected: FAIL because `dida-cli` does not exist yet.

- [ ] **Step 3: Implement `dida-cli` (`main.rs`, `commands.rs`, `ipc_client.rs`, `output.rs`) and `skills/dida-agent/SKILL.md`**

In `ipc_client.rs`, read `ipc.json` (from `%APPDATA%/DidaLike/ipc.json` or `DIDA_IPC_FILE` override), probe `GET /health` with a 100ms connect/read timeout; only forward via `POST /v1/exec` when alive and authorized, otherwise execute directly against `DidaDb::open(&db_path)` (resolving default DB path `%APPDATA%/DidaLike/dida.db` or `--db` / `DIDA_DB_PATH`). Write `skills/dida-agent/SKILL.md` detailing the exact recommended Agent workflow (`agenda` + `free-slots` + `focus stats` → `--dry-run` → `batch` → report `batch_id`).

- [ ] **Step 4: Run all Rust core + CLI tests to verify pass**

Run: `cargo test --workspace`
Expected: PASS (all `dida-core` and `dida-cli` tests pass).

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/dida-cli skills/dida-agent/SKILL.md
git commit -m "feat(cli): add native dida CLI with IPC fallback and Agent SKILL.md"
```

---

### Task 8: Tauri v2 Windows App Shell, Typed Commands & Localhost IPC Server

**Files:**
- Modify: `Cargo.toml` (add `"apps/app/src-tauri"` to workspace members)
- Create: `apps/app/package.json`
- Create: `apps/app/vite.config.ts`
- Create: `apps/app/tsconfig.json`
- Create: `apps/app/index.html`
- Create: `apps/app/src/main.tsx` (minimal smoke mount, expanded in Tasks 9–11)
- Create: `apps/app/src-tauri/Cargo.toml`
- Create: `apps/app/src-tauri/build.rs`
- Create: `apps/app/src-tauri/tauri.conf.json`
- Create: `apps/app/src-tauri/capabilities/default.json`
- Create: `apps/app/src-tauri/src/main.rs`
- Create: `apps/app/src-tauri/src/lib.rs`
- Create: `apps/app/src-tauri/src/commands.rs`
- Create: `apps/app/src-tauri/src/ipc_server.rs`

**Interfaces:**
- Consumes: `dida-core` (all repos, engines & `ipc_protocol::{IpcExecRequest, CliEnvelope}`), `ipc.json` contract from Task 7
- Produces:
  - Localhost HTTP IPC server (`127.0.0.1:<ephemeral_port>`) serving `GET /health` and `POST /v1/exec` (Bearer token auth), emitting Tauri event `dida://data-changed` on any mutating CLI request, removing `ipc.json` on clean exit.
  - Tauri `invoke` commands: `lists_all`, `list_create`, `list_update`, `list_delete`, `tasks_list`, `task_create`, `task_update`, `task_complete`, `task_delete`, `task_restore`, `occurrence_complete`, `occurrence_skip`, `occurrence_override`, `calendar_range`, `eisenhower_list`, `habits_status`, `habit_create`, `habit_update`, `habit_archive`, `habit_checkin`, `focus_start`, `focus_switch_mode`, `focus_finish`, `focus_stats`, `undo_history`, `undo_batch`, `theme_get`, `theme_save`, `theme_export_json`, `theme_import_json`, `local_appearance_get`, `local_appearance_save`.

- [ ] **Step 1: Write failing Rust tests for the localhost IPC server authentication & live event hook**

In `apps/app/src-tauri/src/ipc_server.rs`:
```rust
#[test]
fn ipc_server_rejects_unauthorized_and_executes_authorized_batch_triggering_callback() {
    // Start IpcServer on ephemeral port with in-memory/temp DidaDb and AtomicUsize change counter.
    // Request without Bearer token -> HTTP 401.
    // Request with valid Bearer token executing `batch` -> HTTP 200, ok=true, change counter == 1.
}
```

- [ ] **Step 2: Scaffold frontend dependencies (`apps/app`) & Tauri v2 crate (`src-tauri`)**

Install npm packages in `apps/app` (`react`, `react-dom`, `zustand`, `lucide-react`, `@tauri-apps/api`, `tailwindcss`, `vite`, `@vitejs/plugin-react`, `typescript`, `vitest`, `@testing-library/react`, `jsdom`). Configure `tauri.conf.json` with `transparent: true`, frameless/clean titlebar styling, and Windows WebView2 settings.

- [ ] **Step 3: Implement `ipc_server.rs`, `commands.rs`, `lib.rs`, and `main.rs`**

Wire `AppState` holding `Arc<Mutex<DidaDb>>` + `Arc<HolidayCalendar>` shared cleanly between Tauri commands and `ipc_server`. On any mutating IPC request, emit `dida://data-changed` via `AppHandle::emit`.

- [ ] **Step 4: Run IPC server tests + Tauri check + Vite build**

Run: `cargo test -p dida-app ipc_server && cd apps/app && npm run build`
Expected: PASS (IPC auth + callback tests pass; Vite bundle compiles cleanly).

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock apps/app
git commit -m "feat(desktop): scaffold Tauri v2 Windows app shell, commands, and live CLI IPC server"
```

---

### Task 9: Translucent Design System, App Shell, Todo/Nested-Subtask Views, Eisenhower Matrix & Undo Drawer

**Files:**
- Create: `apps/app/src/styles/tokens.css`
- Create: `apps/app/src/lib/api.ts`
- Create: `apps/app/src/stores/themeStore.ts`
- Create: `apps/app/src/stores/appStore.ts`
- Create: `apps/app/src/components/Sidebar.tsx`
- Create: `apps/app/src/components/TaskListView.tsx`
- Create: `apps/app/src/components/TaskDetailDrawer.tsx`
- Create: `apps/app/src/components/EisenhowerView.tsx`
- Create: `apps/app/src/components/UndoHistoryDrawer.tsx`
- Create: `apps/app/src/components/__tests__/TaskViews.test.tsx`

**Interfaces:**
- Consumes: Tauri commands from Task 8 (`src/lib/api.ts`), `ThemeConfig` / `LocalAppearanceConfig` types
- Produces:
  - CSS token engine (`--bg-surface`, `--bg-glass`, `--blur-radius`, `--accent`, `--radius-card`, `--density-gap`, `--font-scale`) applied live to `:root`
  - `useAppStore` (`activeView`, `tasks`, `lists`, `undoHistory`, `refreshAll()`, mutations)
  - `useThemeStore` (`theme`, `localAppearance`, `applyCssTokens()`, `updateTheme()`, `importThemeJson()`, `exportThemeJson()`)
  - Interactive UI views: Inbox / Today / Next 7 Days / Custom Lists / Completed / Trash (with expandable multi-level subtask tree & full TaskDetailDrawer), Eisenhower 2x2 Matrix with drag-and-drop quadrant reassignment, and UndoHistoryDrawer.

- [ ] **Step 1: Write failing Vitest tests for theme token application, nested subtask rendering & Eisenhower drag reassignment**

In `apps/app/src/components/__tests__/TaskViews.test.tsx`, mock `src/lib/api.ts` and assert:
1. Applying preset `obsidian-dark` and custom accent `#6366f1` updates `:root` CSS variables and hides disabled modules from `Sidebar`.
2. `TaskListView` renders nested subtasks under their parent with independent due-date badges and calls `task_complete` on check.
3. `UndoHistoryDrawer` lists CLI batches and invokes `undo_batch(batch_id)` on click.

- [ ] **Step 2: Run Vitest to verify failure**

Run: `cd apps/app && npx vitest run src/components/__tests__/TaskViews.test.tsx`
Expected: FAIL because components/stores do not exist yet.

- [ ] **Step 3: Implement `tokens.css`, `lib/api.ts`, stores, and Task/Eisenhower/Undo components**

Design with modern translucent minimalism (soft `12–16px` corners, subtle frosted layers, `HarmonyOS Sans SC / MiSans / Microsoft YaHei UI / Inter` font stack, generous whitespace). In `TaskDetailDrawer`, expose full unlocked settings: start/end timeblock & multi-day picker, multi-reminder builder (`soft` / `strong` / `ongoing` + advance offsets), full recurrence selector (solar / lunar / China workday / after-completion), nested subtask quick-add, 4-level priority, tags, and Markdown notes preview/edit.

- [ ] **Step 4: Run Vitest + TypeScript check**

Run: `cd apps/app && npx tsc --noEmit && npx vitest run`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/app/src
git commit -m "feat(ui): add translucent design system, nested task views, Eisenhower matrix, and undo drawer"
```

---

### Task 10: Complete Day / Week Timeline (Planned vs Actual) & Month Calendar Views

**Files:**
- Create: `apps/app/src/components/calendar/layout.ts` (pure overlap-column & cross-midnight slicing helpers)
- Create: `apps/app/src/components/calendar/CalendarView.tsx`
- Create: `apps/app/src/components/calendar/WeekTimeline.tsx`
- Create: `apps/app/src/components/calendar/MonthGrid.tsx`
- Create: `apps/app/src/components/calendar/HabitStrip.tsx`
- Create: `apps/app/src/components/calendar/__tests__/CalendarView.test.tsx`

**Interfaces:**
- Consumes: `api.calendarRange`, `api.habitCheckin`, `api.taskUpdate`, `api.taskCreate`, `useAppStore`
- Produces:
  - `layoutOverlappingBlocks(blocks: TimeBlock[]): PositionedBlock[]` (column packing for concurrent events)
  - `sliceFocusSessionsForDay(sessions: FocusSession[], dayStartMs: number, dayEndMs: number): TimeBlock[]`
  - `CalendarView` supporting Day / Week / Month mode tabs, a **Planned vs Actual** toggle showing actual `focus_sessions` alongside planned timeblocks, drag-to-create/move/resize on the 24h grid, lunar date subtitles in Month view, and a toggleable lightweight `HabitStrip` docked cleanly outside the time-grid.

- [ ] **Step 1: Write failing Vitest tests for overlap packing, cross-midnight focus slicing & CalendarView toggles**

In `CalendarView.test.tsx`, assert:
1. Two overlapping timeblocks (`09:00-10:30` and `09:30-11:00`) receive `colIndex: 0` & `colIndex: 1`, `colCount: 2`.
2. A cross-midnight `FocusSession` (`23:40 -> 00:25`) slices to `23:40-24:00` on Day 1 and `00:00-00:25` on Day 2.
3. Toggling "显示实际专注" renders actual focus blocks alongside planned blocks; toggling "习惯打卡条" shows/hides `HabitStrip` cleanly without touching task blocks.

- [ ] **Step 2: Run Vitest to verify failure**

Run: `cd apps/app && npx vitest run src/components/calendar/__tests__/CalendarView.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Implement `layout.ts`, `WeekTimeline.tsx`, `MonthGrid.tsx`, `HabitStrip.tsx`, and `CalendarView.tsx`**

Ensure zero heavy third-party calendar bloat; keep pointer drag-to-schedule smooth with 15-minute snapping and translucent frosted cards matching `tokens.css`.

- [ ] **Step 4: Run Vitest + TypeScript check**

Run: `cd apps/app && npx tsc --noEmit && npx vitest run`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add apps/app/src/components/calendar
git commit -m "feat(ui): add Day/Week Planned-vs-Actual timeline, Month grid, and toggleable Habit strip"
```

---

### Task 11: Independent Habits Page, Plan-vs-Actual Pomodoro View, Appearance Studio & M1 End-to-End Verification

**Files:**
- Create: `apps/app/src/components/HabitsView.tsx`
- Create: `apps/app/src/components/PomodoroView.tsx`
- Create: `apps/app/src/components/SettingsAppearanceModal.tsx`
- Create: `apps/app/src/App.tsx`
- Modify: `apps/app/src/main.tsx`
- Create: `apps/app/src/components/__tests__/HabitsAndPomodoro.test.tsx`

**Interfaces:**
- Consumes: All Tauri API wrappers (`src/lib/api.ts`), `useAppStore`, `useThemeStore`, Tauri event `dida://data-changed`, views from Tasks 9 & 10
- Produces:
  - Complete runnable M1 Windows Desktop Application wiring all views, real-time `dida://data-changed` listener (instant live refresh when `dida` CLI runs), Independent Habits board (`早间 / 午间 / 晚间 / 全天`, zero overdue badges), Plan-vs-Actual Pomodoro timer (task binding, countdown ↔ count-up flow switcher, auto-log to calendar), and Visual Appearance Studio (`5` presets, accent picker, background image + blur/dim sliders, density/radius/font, module visibility toggles, `theme.json` export/import).

- [ ] **Step 1: Write failing Vitest tests for Habits grouping, Pomodoro mode switching & Appearance Studio JSON import/export**

In `HabitsAndPomodoro.test.tsx`, assert:
1. `HabitsView` groups habits strictly under `早间 / 午间 / 晚间 / 全天` with zero overdue labels, and clicking check-in invokes `habit_checkin`.
2. `PomodoroView` binds a selected task, starts countdown, allows switching to count-up flow mode without resetting elapsed time, and calls `focus_finish` to log actual duration.
3. `SettingsAppearanceModal` switches presets, toggles module visibility, and round-trips `theme.json` export/import.

- [ ] **Step 2: Run Vitest to verify failure**

Run: `cd apps/app && npx vitest run src/components/__tests__/HabitsAndPomodoro.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Implement `HabitsView.tsx`, `PomodoroView.tsx`, `SettingsAppearanceModal.tsx`, `App.tsx`, and `main.tsx`**

Subscribe to `listen("dida://data-changed", () => refreshAll())` in `App.tsx` so any AI Agent CLI invocation updates the open Windows app instantaneously.

- [ ] **Step 4: Run full workspace verification suite (Rust + TypeScript + Vitest + Tauri build check)**

Run:
```powershell
cargo test --workspace && cd apps/app && npx tsc --noEmit && npx vitest run && npm run build && cargo build --release -p dida-cli
```
Expected: All Rust unit & integration tests pass, TypeScript passes with 0 errors, all Vitest suites pass, Vite production bundle succeeds, and `target/release/dida.exe` compiles cleanly.

- [ ] **Step 5: Run live end-to-end M1 smoke test (CLI ↔ running Windows GUI)**

Start the Windows app (`npm run tauri dev` or built binary), verify `%APPDATA%/DidaLike/ipc.json` is created, execute `target/release/dida.exe batch --stdin --json` with a Chinese schedule entry, confirm it appears live in the Week Timeline without manual reload, then click Undo in the Undo History drawer (or run `dida undo`) and confirm live removal.

- [ ] **Step 6: Commit**

```bash
git add apps/app/src
git commit -m "feat(ui): complete M1 Habits, Plan-vs-Actual Pomodoro, Appearance Studio, and app wiring"
```
