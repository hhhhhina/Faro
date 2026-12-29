# M4 HyperOS 4 Lightweight Android, Cloudy Design Language & Windows Alert/Widget Refinement Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver (1) slimmed Windows desktop widgets (keeping ONLY the floating Pomodoro capsule + quick-capture + interactive reminder alert window), (2) upgraded task reminder alerts with one-click "开始专注" (binding the task, starting focus timer, and opening the floating Pomodoro capsule) and 4 snooze presets (`10 / 20 / 30 / 60` min) that automatically escalate the 2nd reminder to `strong` in `dida-core`, (3) a lightweight Cloudy-inspired (`nya-owo/cloudy`) Liquid Glass + Desk Calendar page-flip motion & ambient silk visual language with HyperOS 4 phone portrait & tablet landscape responsive layouts, (4) local CLI-only Android toolchain (`D:\Develop\jdk-17`, `D:\Develop\android-sdk`, `aarch64-linux-android`), and (5) an ultra-lightweight `arm64-v8a` single-`.so` HyperOS 4 Android APK with native Kotlin `AlarmManager`/FullScreenIntent alarms, Wi-Fi-aware `SyncForegroundService`, HyperOS 4 permission checklist, per-device reminder mute policy, and native `RemoteViews` desktop widgets.

**Architecture:** Extend `dida-core` with migration `0004` (`reminder_fires.snooze_count` + auto-escalation to `Strong` on 2nd fire + `ReminderScheduler::list_upcoming` + device-local `DeviceReminderPolicy`), slim Windows native shell to Pomodoro capsule + alert + quick-capture, upgrade the React UI with Cloudy-inspired Liquid Glass CSS tokens, GPU-light ambient silk backdrop, tactile desk-calendar flip primitives, and responsive phone/tablet layouts. For Android HyperOS 4, create `crates/dida-ffi` (pure-Rust `jni`, zero external codegen) linked directly into `apps/app/src-tauri` so only **one** stripped `arm64-v8a` `libdida_app_lib.so` ships in the APK; native Kotlin alarms, Wi-Fi background sync, and pure `AppWidgetProvider`/`RemoteViews` widgets call Rust JNI directly with zero WebView wakeup and zero Jetpack Compose/Glance bloat.

**Tech Stack:** Rust (`dida-core`, `dida-ffi`, `dida-cli`, `dida-app` with `opt-level = "z"`, `lto = "thin"`, `strip = true`, `panic = "abort"`), Tauri v2 Desktop + Mobile (`@tauri-apps/cli` v2), React 19 + TypeScript + Tailwind CSS v4 + `motion/react`, Portable Microsoft OpenJDK 17 (`D:\Develop\jdk-17`), Android CLI SDK/NDK (`D:\Develop\android-sdk`, `platforms;android-35`, `build-tools;35.0.0`, `ndk;27.2.12479018`), Kotlin + `RemoteViews` + Gradle R8 shrink (`arm64-v8a` only).

**Spec:** `docs/superpowers/specs/2026-12-25-didalike-design.md` (Sections 2, 3, 5, 6.5, 7.2, 9.2, 9.3, 11) + User Directives (2026-12-29: HyperOS 4 phone+tablet, ultra-lightweight footprint, local APK build, Windows Pomodoro-capsule-only + interactive focus/snooze 10·20·30·60m alert escalation, `nya-owo/cloudy` design language).

## Global Constraints

- **Offline & China-direct parity:** Zero VPN, zero Google Calendar, zero Google Play Services, zero Google FCM anywhere. Windows desktop builds on `stable-x86_64-pc-windows-gnu`; Android builds locally for `aarch64-linux-android` (`arm64-v8a`) using `D:\Develop\jdk-17` and `D:\Develop\android-sdk`.
- **Ultra-lightweight footprint:** Single `arm64-v8a` ABI for HyperOS 4 devices; single native `.so` (`dida-ffi` linked into `libdida_app_lib.so`, never duplicating `rusqlite`/`chrono-tz`/`tyme4rs`); Rust release profile `opt-level = "z"`, `lto = "thin"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`; Gradle `isMinifyEnabled = true` & `isShrinkResources = true`; pure Android `AppWidgetProvider` + `RemoteViews` (zero Jetpack Compose/Glance overhead); pure CSS GPU-composited ambient shimmer (zero WebGL/Three.js).
- **SQLite & Sync invariants:** Device-local reminder state (`reminder_fires`, `sync_device_reminder_policy`, `local_appearance_config`) MUST NEVER emit `sync_ops` or advance HLC.
- **Reminder escalation rule (shared across Win + Android):** Snooze presets are `10`, `20`, `30`, `60` minutes; every snooze increments `reminder_fires.snooze_count`, and when a snoozed reminder (`snooze_count >= 1`) fires again, `ReminderScheduler` MUST escalate its effective mode to `ReminderMode::Strong` and set `escalated_strong = true`.
- **Windows widget simplification:** Windows exposes ONLY the floating Pomodoro capsule (`capsule`) as a toggleable widget (plus internal `quick-capture` and `reminder-alert`/`strong-alert` windows). Remove `today`, `calendar`, and `habits` Windows desktop widgets cleanly from `windows.rs`, `tray.rs`, `widget-main.tsx`, and `SettingsDesktopTab.tsx`.
- **Motion accessibility & M1–M3 compatibility:** All Cloudy liquid-glass & desk-calendar animations honor `<MotionConfig reducedMotion="user">` and `@media (prefers-reduced-motion: reduce)`; all existing M1–M3 core/CLI/sync invariants and `custom-protocol` embedded assets remain green.

## Review Focus

1. **Reminder snooze escalation across repeated snoozes & restart:** Snoozing a `Soft` reminder (10/20/30/60m) increments `snooze_count` to `1` in SQLite; after restart or next poll, `poll_due` AND `list_upcoming` emit `mode = Strong`, `snooze_count = 1`, `escalated_strong = true`; a second snooze keeps `Strong` (`snooze_count = 2`); `dismiss` still suppresses permanently; zero `sync_ops` written -> pinned in Task 1 tests.
2. **Reminder alert "开始专注" -> floating Pomodoro capsule handoff:** Clicking "开始专注" on either a `Soft` or `Strong` reminder alert starts a task-bound `FocusSession` (`focus_start`), syncs `FocusRuntimeSnapshot` (`focus_runtime_sync` with task id/title & running state), opens/focuses the floating Pomodoro capsule (`widget_toggle("capsule", true)`), dismisses the reminder, stops any ringing chime immediately, and closes the alert window -> pinned in Task 1 tests.
3. **Cloudy Liquid Glass contrast & reduced-motion + responsive phone/tablet layout safety:** Desk-calendar flip transitions and ambient silk backdrop never obscure readable text in both light and dark presets (`mist-light`, `obsidian-dark`, `warm-paper`, etc.), stay static under `prefers-reduced-motion`, and adapt cleanly to HyperOS 4 phone portrait (`<768px` bottom glass bar) and tablet landscape (`>=768px` split view) without breaking existing desktop tests -> pinned in Task 2 tests.
4. **Cross-platform TLS & single-`.so` JNI safety (`dida-ffi`):** `dida-core` builds cleanly with `native-tls` (`schannel`) on Windows and pure-Rust `rustls` on `aarch64-linux-android` (zero OpenSSL C cross-compile); JNI bridge catches panics (`std::panic::catch_unwind`), never leaks raw pointers or crashes Android process on invalid JSON/UTF-8, and enforces `DeviceReminderPolicy` (`all | soft_only | silent`) cleanly -> pinned in Task 3 & Task 4 tests.
5. **HyperOS 4 alarm/widget/APK integrity:** `StrongAlarmActivity` uses `setShowWhenLocked(true)` + `setTurnScreenOn(true)` + `AlarmManager.setAlarmClock` with 10/20/30/60m snooze + focus launch; `SyncForegroundService` runs only on Wi-Fi and stops cleanly on disconnect; local `arm64-v8a` APK builds end-to-end with verified single `libdida_app_lib.so` and compact size -> pinned in Task 5 & Task 6 verification.

---

### Task 1: Reminder Snooze Escalation (`0004`), Windows Widget Slimming & Focus-Linked Alert Window (`dida-core` + `dida-app`)

**Files:**
- Create: `crates/dida-core/src/migrations/0004_m4_reminder_escalation.sql`
- Modify: `crates/dida-core/src/db.rs` (bump `SCHEMA_VERSION = 4`, run migration `0004` idempotently)
- Modify: `crates/dida-core/src/reminders.rs` (add `snooze_count: u32`, `escalated_strong: bool` to `DueReminder`, `SNOOZE_PRESET_MINUTES: [i64; 4] = [10, 20, 30, 60]`, `DeviceReminderPolicy`, `DeviceReminderPolicyRepo`, `ReminderScheduler::list_upcoming`, auto-escalate `mode = Strong` when `snooze_count >= 1`)
- Modify: `crates/dida-core/src/lib.rs` (re-export `DeviceReminderPolicy`, `DeviceReminderPolicyRepo`, `SNOOZE_PRESET_MINUTES`)
- Modify: `apps/app/src-tauri/src/windows.rs` (`TOGGLEABLE_WIDGET_KINDS = ["capsule"]`, remove `today`/`calendar`/`habits` widget descriptors & desktop-layer attachment; widen alert window to `440x320` for "开始专注" + 10/20/30/60m snooze grid; add `open_reminder_alert` handling both `Soft` and `Strong`)
- Modify: `apps/app/src-tauri/src/tray.rs` (keep ONLY `番茄悬浮胶囊` widget item in tray menu; remove `today`/`calendar`/`habits` menu items)
- Modify: `apps/app/src-tauri/src/reminders.rs` (dispatch BOTH `Soft` and `Strong` due reminders to interactive alert window; `Soft` also sends lightweight Windows toast; `Strong` / `escalated_strong` opens strong pulsing ringing alert)
- Modify: `apps/app/src-tauri/src/commands.rs` & `lib.rs` (add `device_reminder_policy_get` / `device_reminder_policy_set` and `reminder_start_focus(fire_key, task_id, occurrence_key, reminder_id, title, target_minutes)` atomic helper command that starts focus session, updates `focus_runtime`, broadcasts `dida://focus-sync`, opens `capsule` widget, and dismisses the reminder!)
- Delete: `apps/app/src/widgets/TodayWidget.tsx`, `apps/app/src/widgets/CalendarWidget.tsx`, `apps/app/src/widgets/HabitsWidget.tsx`
- Modify: `apps/app/src/widgets/WidgetShell.tsx` (retain slim `useGeometryPersistence` for capsule)
- Modify: `apps/app/src/widget-main.tsx` (route ONLY `capsule`, `quick-capture`, and `alert`/`strong-alert`, defaulting to `capsule`)
- Modify: `apps/app/src/widgets/StrongAlertWindow.tsx` (support both `Soft` single gentle chime & `Strong` / escalated looping alarm, primary **"开始专注"** button calling `api.reminderStartFocus(...)` to start timer + pop open Pomodoro capsule, **"稍后提醒"** 4-preset strip **`10 分钟 / 20 分钟 / 30 分钟 / 60 分钟`** with "二次提醒自动升级强提醒" hint, plus **"完成任务"** & **"关闭提醒"**)
- Modify: `apps/app/src/components/SettingsDesktopTab.tsx` (slim desktop widget card to ONLY **"番茄悬浮胶囊"** + quick-capture + autostart + reminder test + device reminder policy selector)
- Modify: `apps/app/src/lib/api.ts`, `apps/app/src/widgets/__tests__/Widgets.test.tsx`, `apps/app/src/components/__tests__/HabitsAndPomodoro.test.tsx`

**Interfaces:**
- Produces:
  - `SNOOZE_PRESET_MINUTES: [i64; 4] = [10, 20, 30, 60]`
  - `DueReminder { ..., pub snooze_count: u32, pub escalated_strong: bool }`
  - `DeviceReminderPolicy { All, SoftOnly, Silent }` + `DeviceReminderPolicyRepo::{load, save}(db)` (device-local `app_meta` key `"device_reminder_policy"`, NEVER emits `sync_ops`)
  - `ReminderScheduler::list_upcoming(db, cal, now_ms, horizon_ms, tz) -> Result<Vec<DueReminder>>`
  - Tauri commands `reminder_start_focus`, `device_reminder_policy_get`, `device_reminder_policy_set`

- [ ] **Step 1: Write failing tests for migration `0004`, snooze escalation, `list_upcoming`, `DeviceReminderPolicy`, slimmed Windows descriptors/tray, and updated `StrongAlertWindow` / `SettingsDesktopTab`**
- [ ] **Step 2: Run targeted Rust & Vitest tests to verify RED**
- [ ] **Step 3: Implement migration `0004`, core escalation logic, slimmed Windows shell, upgraded `StrongAlertWindow` & `SettingsDesktopTab`**
- [ ] **Step 4: Run full workspace Rust + frontend tests & Vite build to verify GREEN, then commit**

```bash
git commit -m "feat(core,app): add 2nd-reminder strong escalation, focus-linked alert popup, and slim Win widgets to Pomodoro capsule"
```

---

### Task 2: Cloudy (`nya-owo/cloudy`) Liquid Glass UI, Desk-Calendar Page-Flip Motion & HyperOS 4 Phone/Tablet Responsive Shell (`apps/app/src`)

**Files:**
- Modify: `crates/dida-core/src/theme.rs` (add optional backward-compatible `glass_style: GlassStyle` (`Liquid` default | `Frosted`) and `ambient_mode: AmbientMode` (`Silk` default | `Glow` | `Minimal`) to `ThemeConfig` with `#[serde(default)]` so existing `theme.json` and M1–M3 tests stay 100% compatible!)
- Modify: `apps/app/src/lib/api.ts` & `apps/app/src/stores/themeStore.ts` (sync `data-glass-style` and `data-ambient-mode` attributes + liquid-glass CSS variables on `document.documentElement`)
- Create: `apps/app/src/components/AmbientBackdrop.tsx` (ultra-lightweight pure GPU CSS silk/aurora ambient layer driven by `--accent-rgb` & active focus breathing state; zero WebGL/canvas, zero CPU loop, static under `prefers-reduced-motion`)
- Create: `apps/app/src/components/DeskCalendarCard.tsx` (Cloudy-inspired tactile Desk Calendar header card in Today view with large tabular day number, weekday, lunar subtitle, daily progress ring, and prev/next page-flip buttons!)
- Modify: `apps/app/src/styles/tokens.css` (Cloudy Liquid Glass dual specular rim highlights, subtle refractive inner sheen, `.liquid-glass`, `.liquid-pill`, `.desk-calendar-sheet`, dark/light contrast polish, safe-area padding helpers)
- Modify: `apps/app/src/components/MotionPrimitives.tsx` (add `SPRING_LIQUID`, `DeskCalendarFlip` 3D subtle perspective page-flip container with direction `-1 | 1`, `RollingDigit` tabular smooth transition)
- Modify: `apps/app/src/components/calendar/CalendarView.tsx` (wrap Day/Week/Month canvas in directional `DeskCalendarFlip` when flipping dates/weeks/months!)
- Modify: `apps/app/src/components/TaskListView.tsx` (integrate compact `DeskCalendarCard` on Today view + liquid-glass row hover specular lift)
- Modify: `apps/app/src/components/PomodoroView.tsx` & `apps/app/src/widgets/PomodoroCapsule.tsx` (Cloudy liquid-glass pill sheen + calm breathing focus halo + smooth rolling timer digits)
- Modify: `apps/app/src/components/SettingsAppearanceModal.tsx` (add compact Cloudy material selector: `液态玻璃 / 柔和毛玻璃` & ambient backdrop selector: `丝绸流光 / 柔和微光 / 极简纯色`, preserving all existing controls & tests!)
- Modify: `apps/app/src/App.tsx`, `apps/app/src/components/Sidebar.tsx`, `apps/app/src/components/TaskDetailDrawer.tsx` (responsive HyperOS 4 phone portrait `<768px` floating liquid-glass bottom navigation bar + slide-over list drawer + full-screen sheet task detail, AND HyperOS 4 tablet landscape `>=768px` sleek split-pane layout!)
- Create: `apps/app/src/components/__tests__/CloudyDesignAndResponsive.test.tsx`

**Interfaces:**
- Produces:
  - `GlassStyle = "liquid" | "frosted"` (default `"liquid"`)
  - `AmbientMode = "silk" | "glow" | "minimal"` (default `"silk"`)
  - `AmbientBackdrop`, `DeskCalendarCard`, `DeskCalendarFlip`, `SPRING_LIQUID`
  - Responsive mobile bottom nav (`data-testid="mobile-bottom-nav"`) shown cleanly on mobile viewports (`md:hidden`) while preserving desktop `Sidebar` (`hidden md:flex`)

- [ ] **Step 1: Write failing tests in `CloudyDesignAndResponsive.test.tsx` and `theme.rs` for backward-compatible `glass_style`/`ambient_mode`, `DeskCalendarCard` date flipping, `AmbientBackdrop` modes, and responsive bottom nav**
- [ ] **Step 2: Run Vitest & `cargo test -p dida-core` to verify RED**
- [ ] **Step 3: Implement Cloudy Liquid Glass design language, `AmbientBackdrop`, `DeskCalendarCard`, `DeskCalendarFlip`, Pomodoro/Capsule polish, and phone/tablet responsive layout**
- [ ] **Step 4: Run `tsc --noEmit && vitest run && npm run build` and `cargo test --workspace --offline && cargo test -p dida-app --features custom-protocol --offline` to verify GREEN, then commit**

```bash
git commit -m "feat(app,core): adopt Cloudy liquid glass material, desk-calendar flip motion, and HyperOS 4 responsive shell"
```

---

### Task 3: Local Lightweight Android CLI Toolchain Installation & Cross-Platform Minimal-Footprint Cargo Setup

**Files:**
- External local tools (outside repo, clean portable paths):
  - `D:\Develop\jdk-17` (Microsoft OpenJDK 17 portable ZIP)
  - `D:\Develop\android-sdk` (Android Command-Line Tools + `platform-tools` + `platforms;android-35` + `build-tools;35.0.0` + `ndk;27.2.12479018`)
  - Rust target `aarch64-linux-android` via `rustup` (`rsproxy.cn`)
- Modify: `Cargo.toml` (add size-optimized `[profile.release]` with `opt-level = "z"`, `lto = "thin"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`)
- Modify: `crates/dida-core/Cargo.toml` & `crates/dida-core/src/sync/webdav.rs` (use `ureq` `native-tls` on non-Android and pure-Rust `ureq` `rustls` on `target_os = "android"` so Android cross-compiles cleanly with ZERO OpenSSL C build!)
- Modify: `apps/app/package.json` & `apps/app/package-lock.json` (add `@tauri-apps/cli` v2 in devDependencies via `npmmirror`)
- Modify: `apps/app/src-tauri/Cargo.toml` & `apps/app/src-tauri/src/{lib.rs,commands.rs,windows.rs,tray.rs,desktop_win.rs,reminders.rs}` (clean `#[cfg(desktop)]` / `#[cfg(not(target_os = "android"))]` gating for desktop-only tray, global-shortcut, window-vibrancy, multi-window capsule/quick-capture, and `#[tauri::mobile_entry_point]` on `run()` so `dida-app` compiles cleanly for BOTH `x86_64-pc-windows-gnu` AND `aarch64-linux-android`!)
- Create: `scripts/build-android-apk.ps1` (reproducible one-command local APK builder with `JAVA_HOME`, `ANDROID_HOME`, `NDK_HOME`, China Gradle mirrors, `arm64-v8a` target)

- [ ] **Step 1: Download & extract portable JDK 17 (`D:\Develop\jdk-17`) and Android Command-Line Tools (`D:\Develop\android-sdk`), accept licenses, install `platform-tools`, `platforms;android-35`, `build-tools;35.0.0`, `ndk;27.2.12479018`, install `aarch64-linux-android` Rust target, and install `@tauri-apps/cli` v2**
- [ ] **Step 2: Configure size-optimized `[profile.release]`, target-gated TLS in `dida-core`, and `#[cfg(desktop)]` / `#[tauri::mobile_entry_point]` gating in `dida-app`**
- [ ] **Step 3: Verify `cargo test --workspace --offline` (Windows) AND `cargo check --target aarch64-linux-android -p dida-core -p dida-app` (Android cross-compile!) both pass with 0 errors**
- [ ] **Step 4: Commit cleanly**

```bash
git commit -m "build(android): add cross-platform TLS, release size optimizations, mobile entry gating, and local APK build script"
```

---

### Task 4: Single-`.so` `dida-ffi` Native JNI Bridge & Tauri Android Project Initialization (`crates/dida-ffi` + `apps/app/src-tauri`)

**Files:**
- Modify: `Cargo.toml` (add `"crates/dida-ffi"` to workspace members)
- Create: `crates/dida-ffi/Cargo.toml` (depends on `dida-core`, `serde`, `serde_json`, `chrono`; target-gated `jni = "0.21"` on `target_os = "android"` or always available for unit-testable pure-Rust JSON dispatcher!)
- Create: `crates/dida-ffi/src/lib.rs` (panic-safe JSON FFI facade + Android `#[no_mangle] pub extern "system" fn Java_com_didalike_app_DidaNativeBridge_*` JNI entry points:
  - `init(db_path)`
  - `listUpcomingReminders(horizon_ms, tz)` (applies `DeviceReminderPolicy` & returns escalated `Strong` on `snooze_count >= 1`!)
  - `markReminderFired(fire_key, task_id, occ_key, reminder_id, now_ms)`
  - `snoozeReminder(fire_key, task_id, occ_key, reminder_id, minutes)` (validates preset/positive minutes, increments `snooze_count`!)
  - `dismissReminder(fire_key, task_id, occ_key, reminder_id, now_ms)`
  - `completeTaskOrOccurrence(task_id, occ_key, tz)`
  - `startFocusFromReminder(fire_key, task_id, occ_key, reminder_id, title)` (starts focus session in SQLite + dismisses reminder!)
  - `widgetTodaySnapshot(date, tz)`
  - `widgetCalendarSnapshot(year, month, tz)`
  - `widgetHabitsSnapshot(date)`
  - `habitCheckin(habit_id, date, delta)`
  - `quickAddTask(raw, tz)`
  - `getDeviceReminderPolicy()` / `setDeviceReminderPolicy(policy)`
  - `lanSyncOnce()` (runs encrypted `LanSyncClient::sync_once` if paired, returns applied count & upcoming alarm refresh flag!)
  - `getLanClientConfig()` (returns paired host addr/status without leaking raw token outside native process))
- Modify: `apps/app/src-tauri/Cargo.toml` & `apps/app/src-tauri/src/lib.rs` (link `dida-ffi` directly into `dida-app` and `pub use dida_ffi::*;` on `#[cfg(target_os = "android")]` so **ONE single `libdida_app_lib.so`** serves BOTH Tauri WebView AND zero-WebView Kotlin alarms/widgets/sync!)
- Run `npx tauri android init` to generate `apps/app/src-tauri/gen/android` and configure:
  - `apps/app/src-tauri/tauri.conf.json` identifier `com.didalike.app`
  - `gen/android/build.gradle.kts` & `gen/android/app/build.gradle.kts` (Aliyun Maven mirrors for offline/China speed, `minSdk = 26`, `targetSdk = 35`, `abiFilters += "arm64-v8a"`, `isMinifyEnabled = true`, `isShrinkResources = true`, ProGuard keep rules for `DidaNativeBridge` & Tauri JNI!)

- [ ] **Step 1: Write failing unit tests in `crates/dida-ffi/src/lib.rs` covering all FFI JSON operations (including snooze -> 2nd reminder strong escalation, `DeviceReminderPolicy` filtering, focus start from reminder, widget snapshots, habit check-in, quick-add, and malformed JSON panic safety)**
- [ ] **Step 2: Run `cargo test -p dida-ffi` to verify RED**
- [ ] **Step 3: Implement `crates/dida-ffi`, link into `dida-app`, initialize Tauri Android project & Gradle R8/arm64-v8a config**
- [ ] **Step 4: Run `cargo test --workspace --offline` AND `cargo check --target aarch64-linux-android -p dida-ffi -p dida-app` to verify GREEN, then commit**

```bash
git commit -m "feat(ffi,android): add single-SO dida-ffi JNI bridge and initialize lightweight arm64-v8a Tauri Android project"
```

---

### Task 5: HyperOS 4 Native Kotlin Layer (Alarms, StrongAlarmActivity, Wi-Fi Sync Service, HyperOS 4 Permission Guide & Lightweight Native Widgets) + Frontend Integration

**Files:**
- Create Kotlin sources under `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/`:
  - `DidaNativeBridge.kt` (`System.loadLibrary("dida_app_lib")` + safe typed wrappers around all `dida-ffi` JSON methods, zero WebView wakeup!)
  - `AlarmScheduler.kt` (schedules upcoming reminders via `AlarmManager.setAlarmClock` for `strong` / escalated reminders and `setExactAndAllowWhileIdle` for `soft`, respecting `DeviceReminderPolicy` `all | soft_only | silent`, creates dedicated notification channels for `soft`, `strong`, `habits`, and merged `sync_ongoing`!)
  - `AlarmReceiver.kt` (fires on exact alarm trigger, marks fired via JNI, launches `FullScreenIntent` `StrongAlarmActivity` for strong/escalated or rich action notification for soft, reschedules next window)
  - `StrongAlarmActivity.kt` (lock-screen full-screen alarm activity using `setShowWhenLocked(true)` + `setTurnScreenOn(true)` + `Ringtone`/`AudioAttributes.USAGE_ALARM` + vibration; Cloudy dark liquid-glass card layout with **「开始专注」** [starts focus via JNI & launches `MainActivity` deep-linked to Pomodoro], **「完成」**, **「稍后提醒：10 / 20 / 30 / 60 分钟（下次自动强提醒）」**, **「关闭」**!)
  - `NotificationActionReceiver.kt` (handles notification bar actions: Complete, Start Focus, Snooze 10/20/30/60m -> reschedules as escalated `Strong`, Dismiss — all directly via JNI!)
  - `BootReceiver.kt` (handles `BOOT_COMPLETED`, `TIME_SET`, `TIMEZONE_CHANGED`, `MY_PACKAGE_REPLACED` to reschedule exact alarms & refresh all 3 widgets)
  - `SyncForegroundService.kt` (Wi-Fi-aware lightweight foreground service registered via `ConnectivityManager.NetworkCallback`: runs ONLY on Wi-Fi when a paired LAN host exists, merges cleanly with the low-disturbance today-schedule ongoing notification, executes periodic/push LAN sync via `DidaNativeBridge.lanSyncOnce()` / socket wake, immediately reschedules `AlarmScheduler` & refreshes widgets on remote changes, and stops automatically when leaving Wi-Fi!)
  - `HyperOsHelper.kt` (checks exact alarm permission, notification + `USE_FULL_SCREEN_INTENT`, battery optimization exemption, and launches HyperOS 4 `com.miui.securitycenter` AutoStart / Background Popup / Lockscreen Display intents with graceful AOSP fallback!)
  - `TodayWidgetProvider.kt`, `CalendarWidgetProvider.kt`, `HabitWidgetProvider.kt` (pure native `AppWidgetProvider` + `RemoteViews` — zero Compose/Glance overhead! Interactive task checkbox, `+` quick-add launch, month/week calendar summary, and one-tap habit check-in!)
  - `MainActivity.kt` (wires deep-link intent extras e.g. `open_view=pomodoro` / `open_view=quick_add` + JavaScript interface / Tauri bridge for HyperOS 4 permission status & settings jumps, and triggers initial `AlarmScheduler` + widget refresh on launch!)
- Create XML resources under `apps/app/src-tauri/gen/android/app/src/main/res/`:
  - `drawable/bg_widget_liquid_glass.xml`, `drawable/bg_alarm_card.xml`, `drawable/bg_pill_accent.xml` (Cloudy rounded translucent drawable styling)
  - `layout/activity_strong_alarm.xml`, `layout/widget_today.xml`, `layout/widget_calendar.xml`, `layout/widget_habits.xml`
  - `xml/widget_today_info.xml`, `xml/widget_calendar_info.xml`, `xml/widget_habits_info.xml`
- Modify: `apps/app/src-tauri/gen/android/app/src/main/AndroidManifest.xml` (declare `SCHEDULE_EXACT_ALARM`, `USE_FULL_SCREEN_INTENT`, `POST_NOTIFICATIONS`, `RECEIVE_BOOT_COMPLETED`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_DATA_SYNC`, `ACCESS_NETWORK_STATE`, `INTERNET`, `VIBRATE`, `WAKE_LOCK`, `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`, all receivers, `StrongAlarmActivity`, `SyncForegroundService`, and 3 `AppWidgetProvider`s!)
- Modify: `apps/app/src/components/SettingsDesktopTab.tsx` (or platform-aware section in `SettingsAppearanceModal.tsx`): on Android / HyperOS 4, show **「澎湃 OS 4 防杀权限自检引导」** (4 check items with one-tap jump buttons) + **「本机提醒策略（全部提醒 / 仅轻提醒 / 仅同步不响铃）」**!

- [ ] **Step 1: Implement Kotlin native layer (`DidaNativeBridge`, `AlarmScheduler`, `AlarmReceiver`, `StrongAlarmActivity`, `NotificationActionReceiver`, `BootReceiver`, `SyncForegroundService`, `HyperOsHelper`, 3 `AppWidgetProvider`s, `MainActivity`) and XML resources/manifest**
- [ ] **Step 2: Wire Android HyperOS 4 permission self-check & per-device reminder policy controls in Settings UI + Vitest tests**
- [ ] **Step 3: Build local `arm64-v8a` APK via `scripts/build-android-apk.ps1` (verifying Kotlin compile, R8 shrink, JNI linking, and APK packaging succeed with exit 0!)**
- [ ] **Step 4: Run Rust workspace tests + Vitest + verify APK contents (`arm64-v8a` only, single `libdida_app_lib.so`, compact size), then commit**

```bash
git commit -m "feat(android): add HyperOS 4 exact/strong alarms, Wi-Fi sync service, permission guide, and lightweight native widgets"
```

---

### Task 6: Final Whole-Branch Review, Merge to `main`, Local Release APK & Windows Release EXE Build + Verification

- [ ] **Step 1: Run full whole-branch code review (`feat/m4-hyperos4`), resolve any Critical/Important findings in one fix wave, and run scoped re-review**
- [ ] **Step 2: Merge `feat/m4-hyperos4` into `main`, verify full Rust + Frontend + `custom-protocol` test suites on `main`, and clean up worktree & SDD scratch**
- [ ] **Step 3: Build final Release Windows binaries (`dida-app.exe` + `dida.exe` with `opt-level = "z"` + `strip = true`) AND final Release Android `arm64-v8a` APK (`scripts/build-android-apk.ps1`), verify binary & APK sizes, verify APK contains single `libdida_app_lib.so` and all 3 widgets + `StrongAlarmActivity`, and run isolated live Windows E2E check!**
