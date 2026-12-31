# Faro v0.8.0 Consolidation, AI Hub, Home Rebuild & Back Navigation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver Faro `0.8.0` — complete repository rename with zero legacy `didalike`/`dida` traces and ≥ 300 KB Android APK trim, consolidated 4-destination shell with catalog-driven 3-page settings, collapse-by-default UI, compact reminder popup, slim composer, desktop/Android back navigation, full AI Hub (connection, requests, approval gate, activity), switchable Cockpit + Adaptive Bubbles Home, and clean `v0.8.0` GitHub Release.

**Architecture:** First rename all crates (`faro-core`/`faro-ffi`/`faro-cli`/`faro-app`), Android package (`com.faro.app`), JNI symbols (`Java_com_faro_app_*`), runtime paths/events/CSS, and trim APK resources; next introduce a `navigationStore` + overlay registry, reusable `CollapsibleSection`, compact alert/composer, and a single-source-of-truth Rust `SettingsCatalog` powering a 3-page settings modal and 4-destination shell (`今天 / 日历 / 专注 / AI`); then add Migration `0008_ai_hub.sql` (extending `brain_dump_queue` + `ai_proposals`, strictly device-local) with global `ai_write_policy` gating MCP writes (`list_ai_inbox` / `act_ai_inbox`, net +1 → 40 tools) and the AI Hub page; finally rebuild the Today Home around one shared widget set with two device-local switchable shells (`cockpit` default and `bubbles` CSS-grid treemap), refresh docs/README/DEVLOG, and verify/publish `v0.8.0`.

**Tech Stack:** Rust (`faro-core`, `faro-ffi`, `faro-cli`, Tauri v2 `faro-app`), SQLite WAL, `windows-sys`, React 19 + TypeScript + Tailwind v4 + Zustand + `motion/react`, Android Kotlin (`OnBackPressedCallback`, `CalendarContract`, `MediaPlayer`, `AlarmManager`, JNI).

**Spec:** [docs/superpowers/specs/2026-12-31-faro-simplify-ai-hub-home-design.md](file:///d:/didalike/docs/superpowers/specs/2026-12-31-faro-simplify-ai-hub-home-design.md)

## Global Constraints

- **Offline-first & zero in-app AI network calls**: Never add an in-app AI chat box or extend/call `ai_provider` (leave `ai_provider` untouched, default off, under AI → Advanced).
- **Zero legacy `didalike`/`dida` traces**: After Task 9, `git grep -iE "dida"` across all tracked files (excluding lockfiles regenerated cleanly and allowed English words `candidate`, `candidates`, `AiDumpCandidate`, `setCandidates`, `Candidate*`) must return 0 matches; `git grep -E "\bM[0-9]\b"` across docs/README/DEVLOG/tests must return 0 matches.
- **No in-code migration from old data locations**: Do not keep code reading `%APPDATA%\DidaLike`, `didalike://`, or legacy `DidaLike` Run keys; local user data copy happens once outside the repo.
- **Strict secret & sync isolation**: Secrets (`ai_provider` API keys, MCP tokens, sync vault key, WebDAV password) are NEVER readable/writable via MCP (`ai_provider` stays strictly read-only); only `theme_config`, `app_preferences`, and task fields sync — `ai_proposals`, AI Hub requests, `ai_write_policy`, `ai_last_seen`, `device_reminder_settings`, `local_appearance_config` (`home_layout`, `home_bubble_order`) NEVER write `sync_ops` or accept remote `app_meta` writes.
- **Resource & binary budgets**: Windows `FaroApp.exe --silent` keeps `0` WebView2 processes (`0 MB`) and Rust host Private memory `<= 11 MB`; Android `arm64-v8a` signed APK trims `>= 300 KB` before feature additions and stays `<= 13,631,488 B` (`13 MiB`) with single `lib/arm64-v8a/libfaro_app_lib.so` and `22 / 22` JNI exports; GPU-only animations (`transform`/`opacity`/`clip-path` only, zero idle rAF/Canvas/blur); zero new npm packages unless justified.
- **Governance caps**: Strictly 4 sidebar destinations (`今天`, `日历`, `专注`, `AI`) + 2 bottom utility (`历史`, `设置`); 3 settings pages (`外观`, `提醒`, `数据与同步`) with `<= 5` Common controls per page and collapsed Advanced rendered from `SettingsCatalog`; MCP net tool growth `<= +2` (target `40` tools = `13 Read + 27 ReadWrite`).
- **Windows WebView2 STA deadlock safety**: All Tauri commands creating/modifying windows remain `pub async fn`; background threads spawn window work via `tauri::async_runtime::spawn`.

## Review Focus

1. **False-positive-safe rename & JNI symbol parity**: Word-boundary rename must preserve `candidate`/`candidates`/`AiDumpCandidate`/`setCandidates` intact while updating every Rust crate, SQL/sync identifier, Android package `com.faro.app`, and all `22 / 22` `Java_com_faro_app_FaroNativeBridge_native*` JNI exports. *(Pinned in Task 1 & Task 2)*
2. **Back navigation unwind order & Android root behavior**: Repeated mouse side-button / `Alt+←` / Android system back gestures must close LIFO overlays (popover → modal → drawer) before popping view/scope history, and at the root on Android must call `moveTaskToBack(true)` (never `finish()`). *(Pinned in Task 3)*
3. **Approval gate bypass, replay security & stale proposal safety**: Under `ai_write_policy = "approve"`, every write tool (including `undo_batch`) except `act_ai_inbox` must queue instead of mutating DB; accepting a proposal must re-run secret/path validation (e.g. rejecting `https://` wallpaper or forbidden keys) and mark proposals whose target task/entity changed or disappeared since queueing as `"stale"` without partial writes. *(Pinned in Task 6)*
4. **AI Hub sync isolation & migration `0008` upgrade safety**: Migrating an existing v7 database with pre-existing `brain_dump_queue` rows (`processed`/`dismissed`) must preserve all rows without violating the widened `CHECK` constraint; creating/claiming/proposing AI Hub rows and toggling `ai_write_policy` must emit `0` `sync_ops` and reject remote `app_meta` injection of `ai_write_policy`/`ai_last_seen`. *(Pinned in Task 6)*
5. **Home AdaptiveBubble stability & non-Today full-width behavior**: Switching `cockpit ⇄ bubbles`, dragging bubbles to reorder, or changing scope from `today` to `inbox`/`next7`/`list`/`tag` must never cause layout loops (no rAF/state oscillation), must give Tasks full width when scope != `today`, and must persist `home_layout` and `home_bubble_order` strictly device-locally. *(Pinned in Task 8)*

---

### Task 1: Full Rust & Workspace Rename (`dida-*` → `faro-*`, `0.8.0`, Remove `dida.exe` & Legacy Paths)

**Files:**
- Modify: `Cargo.toml`, `Cargo.lock`
- Move/Modify: `crates/dida-core/**` → `crates/faro-core/**`
- Move/Modify: `crates/dida-ffi/**` → `crates/faro-ffi/**`
- Move/Modify: `crates/dida-cli/**` → `crates/faro-cli/**` (delete `src/bin/dida.rs`, remove `dida` `[[bin]]` entry)
- Modify: `apps/app/src-tauri/Cargo.toml`, `apps/app/src-tauri/src/**`
- Rename SQL migration files under `crates/faro-core/src/migrations/`: `0002_indexes_and_reminders.sql`, `0003_sync_engine.sql`, `0004_reminder_escalation.sql`, `0005_icebreaker_and_economy.sql`, `0006_memory_and_brain_dump.sql`, `0007_task_reminder_message.sql`

**Interfaces:**
- Produces:
  - Workspace crates `faro-core`, `faro-ffi`, `faro-cli`, `faro-app` (lib `faro_app_lib`), version `0.8.0`
  - Core types `FaroDb`, `FaroError`, `NoopMcpHostOps`, `FARO_*` env vars, data dir `Faro/faro.db`, WebDAV root `/Faro/sync`, `.faroenc`, mDNS `_faro._tcp.local.`, pairing `faro://` only (no legacy `didalike://` parse), KDF domain `b"faro-pair-v1:"`, header `X-Faro-Device-Id`, events `faro://data-changed`, `faro://focus-sync`, `faro://strong-alert`, `faro://widget-style-changed`
  - JNI export prefix `Java_com_faro_app_FaroNativeBridge_native*` (`22` exports in `crates/faro-ffi/src/lib.rs`)

- [ ] **Step 1: Move crate directories and rename workspace/package manifests to `faro-*` at version `0.8.0`, removing `dida.exe` bin target**
- [ ] **Step 2: Rename all Rust identifiers, env vars, runtime paths, sync constants, event names, migration filenames, and remove legacy compatibility branches (preserving `candidate`/`candidates`/`AiDumpCandidate`)**
- [ ] **Step 3: Strip milestone `M<n>` labels from Rust test names, comments, and migration headers**
- [ ] **Step 4: Run full Rust test suite & verify zero stray `dida` hits in Rust sources**

Run:
```powershell
cargo test -p faro-core --release --offline
cargo test -p faro-ffi --release --offline
cargo test -p faro-cli --release --offline
cargo test -p faro-app --release --features custom-protocol --offline
```
Expected: All 4 crates compile cleanly and pass 100% (0 failures); `git grep -iE "dida" -- crates/ apps/app/src-tauri/src Cargo.toml` returns only `candidate`/`candidates`/`AiDumpCandidate`.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "refactor(rust): rename crates, types, paths and protocols from dida to faro (0.8.0)"
```

---

### Task 2: Full Android & Frontend Rename + APK Headroom Trim (≥ 300 KB Saved)

**Files:**
- Modify: `apps/app/package.json`, `apps/app/package-lock.json`, `apps/app/src-tauri/tauri.conf.json`, `apps/app/src-tauri/capabilities/*.json`, `scripts/build-android-apk.ps1`
- Move/Modify: `apps/app/src-tauri/gen/android/app/src/main/java/com/didalike/app/**` → `.../com/faro/app/**` (including `DidaNativeBridge.kt` → `FaroNativeBridge.kt`, `DidaExecutors.kt` → `FaroExecutors.kt`)
- Move/Modify: `apps/app/src-tauri/gen/android/buildSrc/src/main/java/com/didalike/app/**` → `.../com/faro/app/**`
- Modify: `apps/app/src-tauri/gen/android/app/build.gradle.kts`, `AndroidManifest.xml`, `proguard-rules.pro`, `res/values*/themes.xml`, `res/mipmap-*/*` (WebP conversion)
- Modify: `apps/app/src/**` (CSS `dida-*` → `faro-*`, events `dida://*`/`dida:*` → `faro://*`/`faro:*`, `DidaAndroidBridge` → `FaroAndroidBridge`, `faro-icon.png` → `faro-icon.webp` or compressed)
- Rename frontend test files: `M5M6Features.test.tsx` → `EconomyAndMemory.test.tsx`, `M7Features.test.tsx` → `PersonalizationAndMotion.test.tsx`; strip `M<n>` labels from all frontend test descriptions/comments

**Interfaces:**
- Consumes: Task 1 Rust `faro://` events, `faro_app_lib`, `Java_com_faro_app_FaroNativeBridge_native*`
- Produces: Clean `com.faro.app` Android package with `FaroNativeBridge` (22 JNI methods) + `FaroAndroidBridge` JS interface, `faro-*` frontend CSS/events, `FARO_KEYSTORE_*` / `~\.faro` in `scripts/build-android-apk.ps1`, and ≥ 300 KB APK size reduction (`resourceConfigurations += listOf("zh", "zh-rCN", "en")` + WebP launcher/in-app icons)

- [ ] **Step 1: Rename Android package `com.didalike.app` → `com.faro.app`, Kotlin classes/files, manifest/themes (`Theme.faro_app`/`Theme.FaroAlarm`), Gradle signing env vars (`FARO_KEYSTORE_*`), ProGuard rules, `tauri.conf.json` (`com.faro.app`, `0.8.0`), and `scripts/build-android-apk.ps1`**
- [ ] **Step 2: Apply APK headroom trim (≥ 300 KB): add `resourceConfigurations += listOf("zh", "zh-rCN", "en")` in `build.gradle.kts` and convert mipmap launcher PNGs + `faro-icon.png` to WebP (verifying crisp rendering & valid adaptive icon references)**
- [ ] **Step 3: Rename all frontend `dida-*`/`dida://`/`dida:*`/`DidaAndroidBridge` tokens, `package.json` (`faro-app`, `0.8.0`), rename milestone test files and strip `M<n>` test labels**
- [ ] **Step 4: Run frontend verification + grep hygiene audit**

Run:
```powershell
Set-Location apps\app; npx tsc --noEmit && npx vitest run && npm run build
```
and from root: `git grep -iE "dida" -- apps/ crates/ scripts/ skills/` (confirm 0 hits outside `candidate`/`candidates`/`AiDumpCandidate`/`setCandidates`).
Expected: 0 TS errors, 100% Vitest pass, production Vite build succeeds, 0 stray `dida` hits.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "refactor(android,web): complete faro rename, strip milestone labels and trim APK assets"
```

---

### Task 3: Back Navigation Stack, Overlay Registry, Desktop Side Buttons & Android System Back

**Files:**
- Create: `apps/app/src/stores/navigationStore.ts`
- Create: `apps/app/src/hooks/useBackHandler.ts`
- Create: `apps/app/src/components/__tests__/NavigationAndBack.test.tsx`
- Modify: `apps/app/src/stores/appStore.ts`, `apps/app/src/App.tsx`, `apps/app/src/components/Sidebar.tsx`, `apps/app/src/lib/api.ts`, `apps/app/src/lib/androidBridge.ts`
- Modify: `apps/app/src-tauri/src/desktop_win.rs`, `apps/app/src-tauri/src/windows.rs` (native `WM_XBUTTONUP` Win32 subclass hook emitting `faro://nav-back` / `faro://nav-forward` so WebView2 never swallows side buttons)
- Modify: `apps/app/src-tauri/gen/android/app/src/main/java/com/faro/app/MainActivity.kt`, `apps/app/src-tauri/gen/android/app/src/main/AndroidManifest.xml` (`android:enableOnBackInvokedCallback="true"`)

**Interfaces:**
- Produces:
  - `useNavigationStore`: `{ backStack: ActiveView[], forwardStack: ActiveView[], pushView(prev: ActiveView), goBack(): boolean, goForward(): boolean, canGoBack: boolean, canGoForward: boolean, registerOverlay(id: string, close: () => void): () => void, popTopOverlay(): boolean }`
  - `useBackHandler(open: boolean, close: () => void)`: registers/unregisters LIFO overlay close callback while `open` is true
  - `window.__faroBack: () => boolean` (exposed on `window` by `App.tsx`; returns `true` if an overlay closed or view popped, `false` at root)
  - Desktop Tauri events `faro://nav-back`, `faro://nav-forward` + mouse `button === 3/4` + `Alt+ArrowLeft/Right` + titlebar back/forward buttons
  - Android `MainActivity.kt`: `OnBackPressedCallback` invoking `webView.evaluateJavascript("window.__faroBack ? window.__faroBack() : false")` — if `"false"` (or WebView not ready), calls `moveTaskToBack(true)` (never `finish()`)

- [ ] **Step 1: Write failing tests in `NavigationAndBack.test.tsx`**
  - Pin Review Focus #2: LIFO overlay unwind (popover → modal → drawer) closes overlays before popping view history; `goBack()` / `goForward()` navigate view stack; `Alt+ArrowLeft` / `Alt+ArrowRight` and mouse `mouseup` `button === 3` / `button === 4` trigger back/forward; `window.__faroBack()` returns `true` while unwinding and `false` at root.
- [ ] **Step 2: Run Vitest on `NavigationAndBack.test.tsx` to verify RED**
- [ ] **Step 3: Implement `navigationStore.ts`, `useBackHandler.ts`, `App.tsx` global listeners & `window.__faroBack`, `Sidebar.tsx` titlebar back/forward buttons, register `useBackHandler` on existing modals/drawers, add Win32 `WM_XBUTTONUP` emitter in `desktop_win.rs` & Android `MainActivity.kt` `OnBackPressedCallback` + manifest `enableOnBackInvokedCallback="true"`**
- [ ] **Step 4: Run tests (frontend + Rust `faro-app`) to verify GREEN**

Run: `npx tsc --noEmit && npx vitest run src/components/__tests__/NavigationAndBack.test.tsx` (in `apps/app`) and `cargo test -p faro-app --release --features custom-protocol --offline` (in root).
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "feat(nav): add unified back/forward history stack, overlay registry, side buttons and Android back"
```

---

### Task 4: Reusable `CollapsibleSection`, Restyled Compact Reminder Popup & Slim Add-Task Composer

**Files:**
- Create: `apps/app/src/components/CollapsibleSection.tsx`
- Create: `apps/app/src/components/__tests__/SlimUiAndAlerts.test.tsx`
- Modify: `apps/app/src/widgets/StrongAlertWindow.tsx`, `apps/app/src-tauri/src/windows.rs` (alert dimensions `360 × 190` + update unit test)
- Modify: `apps/app/src/components/TaskComposerCard.tsx`, `apps/app/src/widgets/QuickCaptureBar.tsx`
- Modify: `apps/app/src/components/TaskDetailDrawer.tsx`, `apps/app/src/components/TaskListView.tsx`, `apps/app/src/components/UndoHistoryDrawer.tsx` (adopt `CollapsibleSection`, collapsed by default)
- Update affected tests: `apps/app/src/widgets/__tests__/Widgets.test.tsx`, `apps/app/src/components/__tests__/PersonalizationAndMotion.test.tsx`, `apps/app/src/components/__tests__/TaskViews.test.tsx`

**Interfaces:**
- Produces:
  - `CollapsibleSection({ sectionId, title, badge?, defaultOpen?: false, rightSlot?, children })` — collapsed by default, persists open state per `sectionId` in `localStorage` under `faro:collapse:<sectionId>`, uses GPU-only `SmoothCollapse`
  - Compact `StrongAlertWindow` (`360 × 190`): header bell + title (≤2 lines) + body/time/list + close; primary row `[ 开始专注 X 分钟 ]` + `[ 完成 ]`; quiet action bar `[ 稍后 ▾ ]` (popover menu listing dynamic snooze presets + conditional auto-escalation caption inside menu only), `[ 先试 X 分钟 ]`, `[ 忽略 ]`
  - Slim `TaskComposerCard` & `QuickCaptureBar`: single NLP input + inline editable chips rendered ONLY for parsed or non-default fields (click chip → compact single-field popover) + quiet `＋ 细节` toggling collapsed `More` (reminder, repeat, resistance, custom reminder text, step 0, notes, subtasks) + optional `onAskAiRefine?(task: Task)` post-create toast hook

- [ ] **Step 1: Write failing tests in `SlimUiAndAlerts.test.tsx`**
  - `CollapsibleSection starts collapsed by default and persists toggle state per sectionId`
  - `StrongAlertWindow renders compact 2-primary layout, hides snooze buttons inside 稍后 popover with conditional escalation note, and preserves sound/auto-close/focus/icebreaker/complete`
  - `TaskComposerCard shows only one input initially, surfaces NLP-parsed fields as clickable inline chips, keeps details collapsed under ＋ 细节, and creates full task on submit`
- [ ] **Step 2: Run Vitest on `SlimUiAndAlerts.test.tsx` to verify RED**
- [ ] **Step 3: Implement `CollapsibleSection`, compact `StrongAlertWindow` + `windows.rs` (`360 × 190`), slim `TaskComposerCard` & `QuickCaptureBar`, and apply `CollapsibleSection` across `TaskDetailDrawer`, `TaskListView`, and `UndoHistoryDrawer`**
- [ ] **Step 4: Run tests (frontend full Vitest + `faro-app` Rust tests) to verify GREEN**

Run: `npx tsc --noEmit && npx vitest run` (in `apps/app`) and `cargo test -p faro-app --release --features custom-protocol --offline` (in root).
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "feat(ui): add CollapsibleSection, compact 360x190 alert popup and slim chip-based composer"
```

---

### Task 5: Settings Catalog (`faro-core`) + 4-Destination Shell, Focus Hub, History Drawer & 3-Page Settings

**Files:**
- Modify: `crates/faro-core/src/settings.rs` (`SettingsCatalogEntry`, `SettingsLevel`, `SettingsFieldKind`, `settings_catalog()`), `crates/faro-core/src/theme.rs` (`HomeLayout`, `LocalAppearanceConfig.home_layout`, `home_bubble_order` — device-local, never syncs), `crates/faro-core/src/lib.rs`, `crates/faro-core/src/mcp.rs` (`get_settings` includes catalog descriptions when requested or via `catalog` field)
- Modify: `apps/app/src-tauri/src/commands.rs`, `apps/app/src-tauri/src/lib.rs` (expose `settings_catalog_get`)
- Modify: `apps/app/src/lib/api.ts`, `apps/app/src/stores/appStore.ts`, `apps/app/src/stores/themeStore.ts`
- Create: `apps/app/src/components/FocusHubView.tsx` (tabs: `专注计时 / 每日习惯 / 奖励`)
- Create: `apps/app/src/components/HistoryDrawer.tsx` (tabs: `已完成 / 回收站 / 撤销记录 / AI 活动`, registered with `useBackHandler`)
- Create: `apps/app/src/components/CatalogSettingsRenderer.tsx` (generic renderer driven by `SettingsCatalogEntry[]`)
- Create: `apps/app/src/components/__tests__/ConsolidatedShellAndSettings.test.tsx`
- Modify: `apps/app/src/components/Sidebar.tsx`, `apps/app/src/App.tsx`, `apps/app/src/components/SettingsAppearanceModal.tsx`, `apps/app/src/components/SettingsSyncTab.tsx`
- Delete: `apps/app/src/components/SettingsDesktopTab.tsx` (replaced by concise `Reminders` tab + `CatalogSettingsRenderer`), `apps/app/src/components/UndoHistoryDrawer.tsx` (superseded by `HistoryDrawer.tsx`)
- Update affected tests (`HabitsAndPomodoro.test.tsx`, `CloudyDesignAndResponsive.test.tsx`, `PersonalizationAndMotion.test.tsx`, `TaskViews.test.tsx`, `EconomyAndMemory.test.tsx`) to match the 4-destination shell & 3-page settings

**Interfaces:**
- Produces:
  - Rust: `pub enum HomeLayout { Cockpit, Bubbles }`, `LocalAppearanceConfig.{home_layout, home_bubble_order}` (never synced), `pub fn settings_catalog() -> Vec<SettingsCatalogEntry>`
  - Tauri command: `settings_catalog_get() -> Vec<SettingsCatalogEntry>`
  - Frontend `AppViewKey = "today" | "calendar" | "focus" | "ai"` + `TodayScope = { kind: "today" | "inbox" | "next7" } | { kind: "list"; listId: string } | { kind: "tag"; tag: string }` + `TodayDisplayMode = "list" | "matrix"` + `FocusTab = "timer" | "habits" | "rewards"` + `historyDrawerOpen` / `historyTab`
  - 3-page `SettingsAppearanceModal` (`外观 / 提醒 / 数据与同步`), each page with `<= 5` Common controls + collapsed `高级设置` rendered via `CatalogSettingsRenderer` + `让 AI 调整…` button (wired to AI Hub request in Task 7)

- [ ] **Step 1: Write failing tests in `crates/faro-core/src/settings.rs` & `ConsolidatedShellAndSettings.test.tsx`**
  - Rust: `settings_catalog_covers_all_preferences_and_device_reminder_fields` and `local_appearance_home_layout_never_emits_sync_ops`.
  - Frontend: Sidebar renders strictly 4 destinations (`今天 / 日历 / 专注 / AI`) + 2 bottom utility (`历史 / 设置`); Focus view switches `专注计时 / 每日习惯 / 奖励`; History drawer switches `已完成 / 回收站 / 撤销记录 / AI 活动` and unwinds on back; Settings modal renders 3 pages (`外观 / 提醒 / 数据与同步`) with `<= 5` Common controls per page (single 4-way reminder channel choice, compact sound row) and expands collapsed Advanced controls rendered generically from `settings_catalog`.
- [ ] **Step 2: Run targeted Rust & Vitest tests to verify RED**
- [ ] **Step 3: Implement `settings_catalog()`, `HomeLayout`/`home_bubble_order`, `settings_catalog_get`, 4-destination shell (`Sidebar`/`App`/`appStore`), `FocusHubView`, `HistoryDrawer`, `CatalogSettingsRenderer`, and slim 3-page `SettingsAppearanceModal` (removing `SettingsDesktopTab.tsx` & `visible_modules` UI)**
- [ ] **Step 4: Run full Rust (`faro-core`, `faro-app`) & frontend (`tsc && vitest`) suites to verify GREEN**
- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "feat(shell,settings): consolidate to 4 destinations, 3 catalog-driven settings pages, Focus hub and History drawer"
```

---

### Task 6: AI Hub Backend — Migration `0008_ai_hub.sql`, Proposal Approval Gate, MCP (`list_ai_inbox` / `act_ai_inbox`) & CLI

**Files:**
- Create: `crates/faro-core/src/migrations/0008_ai_hub.sql`
- Create: `crates/faro-core/src/ai_hub.rs`
- Modify: `crates/faro-core/src/db.rs` (`SCHEMA_VERSION = 8`), `crates/faro-core/src/lib.rs`, `crates/faro-core/src/memory.rs`, `crates/faro-core/src/sync/engine.rs` (strict sync isolation for AI Hub tables & `ai_write_policy`/`ai_last_seen`)
- Modify: `crates/faro-core/src/mcp.rs` (fold `list_brain_dumps` into `list_ai_inbox`, add `act_ai_inbox`, global `approve` gate on all other write tools including `undo_batch`, `ai_last_seen` tracking, `pending_requests`/`pending_proposals` in `get_focus_brief`, atomic replay with stale detection & secret/path re-validation → **40 tools total**)
- Modify: `crates/faro-core/src/ipc_protocol.rs`, `apps/app/src-tauri/src/commands.rs`, `apps/app/src-tauri/src/ipc_server.rs`, `apps/app/src-tauri/src/lib.rs`
- Modify: `crates/faro-cli/src/commands.rs`, `crates/faro-cli/src/ipc_client.rs`, `crates/faro-cli/src/output.rs`, `crates/faro-cli/tests/cli_integration.rs`
- Modify: `skills/faro-agent/SKILL.md`

**Interfaces:**
- Produces:
  - Migration `0008_ai_hub.sql`: rebuilds `brain_dump_queue` preserving existing rows (`status IN ('pending','claimed','done','rejected','cancelled','processed','dismissed')`, new columns `kind`, `context_json`, `result_summary`, `batch_id`, `claimed_at`, `done_at`) + creates `ai_proposals(id, request_id, tool, args_json, summary, status, created_at, decided_at, batch_id)`
  - `AiWritePolicy` (`Auto | Approve`, default `Auto`), `AiLastSeen { agent_name, seen_at, calls_today, day_key }`
  - `AiHubRepo`: `get_write_policy`, `set_write_policy`, `get_last_seen`, `record_agent_seen`, `create_request`, `list_requests`, `claim_request`, `complete_request`, `cancel_request`, `queue_proposal`, `list_proposals`, `accept_proposal`, `accept_all_proposals`, `reject_proposal`, `list_ai_activity`
  - MCP tools (`40` total = `13 Read + 27 ReadWrite`): `list_ai_inbox` (replaces `list_brain_dumps`), `act_ai_inbox` (`action: "claim" | "complete" | "propose"`)
  - Tauri commands: `ai_hub_status_get`, `ai_write_policy_set`, `ai_request_create`, `ai_request_list`, `ai_request_cancel`, `ai_proposal_list`, `ai_proposal_accept`, `ai_proposal_accept_all`, `ai_proposal_reject`, `ai_activity_list`
  - CLI: `faro ai requests [ls|add|cancel]`, `faro ai proposals [ls]`, `faro ai accept <id|--all>`, `faro ai reject <id>`

- [ ] **Step 1: Write failing Rust tests in `crates/faro-core/src/ai_hub.rs`, `mcp.rs`, `sync/engine.rs`, and `crates/faro-cli/tests/cli_integration.rs`**
  - Pin Review Focus #3: under `approve`, `create_task`, `update_settings`, and `undo_batch` queue as proposals (`{ queued: true, proposal_id }`) without mutating DB; `act_ai_inbox` runs immediately; accepting replays atomically and creates an undo batch; accepting a proposal whose target task was deleted or modified since queueing marks it `"stale"` without partial writes; re-validates secrets/`https://` wallpaper at replay time!
  - Pin Review Focus #4: upgrading a v7 DB with `processed`/`dismissed` `brain_dump_queue` rows preserves every row cleanly; creating/claiming requests, queueing/accepting proposals, and toggling `ai_write_policy` emit `0` `sync_ops` for AI Hub metadata/tables; remote `app_meta` ops for `ai_write_policy` and `ai_last_seen` return `OpOutcome::Rejected`.
  - Pin MCP tool list count == `40`, `get_focus_brief` includes `pending_requests` & `pending_proposals`, `ai_last_seen` updates from `initialize.clientInfo`, CLI `faro ai requests/proposals/accept/reject` work end-to-end.
- [ ] **Step 2: Run targeted `cargo test` to verify RED**
- [ ] **Step 3: Implement `0008_ai_hub.sql`, `ai_hub.rs`, MCP gate & tools, Tauri/IPC commands, CLI `faro ai` subcommands, and update `skills/faro-agent/SKILL.md`**
- [ ] **Step 4: Run full Rust test suite across all 4 crates (`--release --offline`) to verify GREEN**
- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "feat(ai-hub): add migration 0008, approval gate, 40-tool MCP inbox and faro ai CLI"
```

---

### Task 7: AI Hub Frontend (`AiHubView.tsx`), Android Read-Only Activity & Cross-App "Ask AI" Flows

**Files:**
- Create: `apps/app/src/stores/aiHubStore.ts`
- Create: `apps/app/src/components/AiHubView.tsx`
- Create: `apps/app/src/components/__tests__/AiHubView.test.tsx`
- Modify: `apps/app/src/lib/api.ts`, `apps/app/src/App.tsx`, `apps/app/src/components/HistoryDrawer.tsx` (wire `AI 活动` tab to `aiActivityList`), `apps/app/src/components/SettingsAppearanceModal.tsx` (wire `让 AI 调整…` buttons to create AI request with settings group context), `apps/app/src/components/TaskComposerCard.tsx` (post-create toast `让 AI 整理` when agent has connected)
- Delete: `apps/app/src/components/BrainDumpModal.tsx` (superseded by `AiHubView` Requests with `kind = "dump"`)
- Modify: `apps/app/src/components/SettingsAiMemoryTab.tsx` (slimmed to serve as the collapsed `高级` memory/provider panel inside `AiHubView`, leaving `ai_provider` untouched & default off)

**Interfaces:**
- Consumes: Task 6 Tauri commands (`ai_hub_status_get`, `ai_write_policy_set`, `ai_request_*`, `ai_proposal_*`, `ai_activity_list`)
- Produces:
  - `useAiHubStore`: `{ status, requests, proposals, activity, loadAll, setWritePolicy, createRequest, cancelRequest, acceptProposal, acceptAllProposals, rejectProposal }` (auto-refreshes on `faro://data-changed`)
  - `AiHubView`: desktop renders 6 `CollapsibleSection` blocks (Connection summary + Pending Requests/Proposals open by default; Activity, Policy, Advanced collapsed by default); Android renders compact read-only Activity view (`isAndroidNative()`)

- [ ] **Step 1: Write failing tests in `AiHubView.test.tsx`**
  - Desktop view shows connection status, last agent seen, one-click config copy snippets (Antigravity / Claude / Cursor / Codex / `faro mcp`), policy toggle (`auto ⇄ approve`), creating & cancelling requests with template chips, approving/rejecting/accept-all proposals (including stale proposal display), and undoing AI activity batches.
  - Android view (`isAndroidNative() === true`) renders compact read-only AI activity list without MCP host controls.
  - Settings `让 AI 调整…` creates an AI request with settings-group context; TaskComposerCard post-create toast offers `让 AI 整理` only when `status.last_seen` exists.
- [ ] **Step 2: Run Vitest on `AiHubView.test.tsx` to verify RED**
- [ ] **Step 3: Implement `aiHubStore.ts`, `AiHubView.tsx`, wire `HistoryDrawer` AI Activity tab, Settings & Composer "Ask AI" shortcuts, remove `BrainDumpModal.tsx`**
- [ ] **Step 4: Run `npx tsc --noEmit && npx vitest run` (in `apps/app`) to verify GREEN**
- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "feat(ai-hub): add AI Hub destination, proposal approval UI, config copy and cross-app Ask AI shortcuts"
```

---

### Task 8: Rebuilt Home ("今天") — Shared Widget Set + Switchable Cockpit & Adaptive Bubbles Shells

**Files:**
- Create: `apps/app/src/components/home/AdaptiveBubble.tsx`
- Create: `apps/app/src/components/home/HomeWidgets.tsx` (`StatusStrip`, `FocusHeroWidget`, `DateTimelineWidget`, `HabitsBubble`, `RewardsBubble`, `AiBubble`)
- Create: `apps/app/src/components/home/CockpitShell.tsx`
- Create: `apps/app/src/components/home/BubblesShell.tsx`
- Create: `apps/app/src/components/home/TodayHomeView.tsx`
- Create: `apps/app/src/components/__tests__/TodayHome.test.tsx`
- Modify: `apps/app/src/components/TaskListView.tsx` (clean Tasks widget with inline scope filter `今天 / 收集箱 / 7天 / 清单▾ / 标签▾` + `列表 ⇄ 四象限` toggle + collapsible task groups with only `今天` open by default; remove old classification bar & right-side `HabitPanel` from TaskListView)
- Modify: `apps/app/src/App.tsx` (mount `TodayHomeView` for `activeView.key === "today"`), `apps/app/src/components/DeskCalendarCard.tsx` (compact mode support for Date widget)

**Interfaces:**
- Consumes: `useThemeStore` (`localAppearance.home_layout`, `home_bubble_order`, `saveLocalAppearance`), `useAppStore`, `useEconomyStore`, `useAiHubStore`, `usePreferencesStore`, `CollapsibleSection`
- Produces:
  - `TodayHomeView`: header with scope filter (`今天 / 收集箱 / 7天 / 清单▾ / 标签▾`), `列表 ⇄ 四象限` toggle, and `驾驶舱 ⇄ 泡泡板` layout switch; when scope != `today`, Tasks takes full width and side bubbles hide
  - `AdaptiveBubble`: computes `icon | summary | expanded` from content count + `ResizeObserver` container width (no rAF loops) + pin button
  - `BubblesShell`: CSS-grid treemap with content-weight `S / M / L` spans, pointer drag-to-reorder (`transform` only, persists `home_bubble_order`), FLIP `transform/opacity` transitions respecting `animation_level` & `prefers-reduced-motion`

- [ ] **Step 1: Write failing tests in `TodayHome.test.tsx`**
  - Pin Review Focus #5:
    - Cockpit is default shell showing StatusStrip, FocusHero, Date+Timeline, Tasks (only Today group open), and adaptive secondary bubbles (empty bubble shrinks to icon state; actionable bubble shows summary/expanded).
    - Switching `驾驶舱 ⇄ 泡泡板` persists `home_layout` to `localAppearance` (device-local) and renders BubblesShell treemap with weight-based S/M/L classes and drag-to-reorder updating `home_bubble_order`.
    - Switching scope to `inbox` / `next7` / `list` / `tag` expands Tasks to full width and hides secondary bubbles; switching `列表 ⇄ 四象限` renders Eisenhower matrix inline inside Today.
    - Clicking Date timeline jumps to Calendar day view and pushes history so `window.__faroBack()` returns to Today.
- [ ] **Step 2: Run Vitest on `TodayHome.test.tsx` to verify RED**
- [ ] **Step 3: Implement `AdaptiveBubble`, `HomeWidgets`, `CockpitShell`, `BubblesShell`, `TodayHomeView`, slim `TaskListView`, and wire into `App.tsx`**
- [ ] **Step 4: Run `npx tsc --noEmit && npx vitest run && npm run build` (in `apps/app`) to verify GREEN**
- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "feat(home): rebuild Today home with shared widgets, Cockpit default and Adaptive Bubbles shell"
```

---

### Task 9: Docs Overhaul, Repo Hygiene, Local Data Copy, Full Verification & Release Builds

**Files:**
- Create/Move: `docs/design/` (clean renamed design docs for core architecture, anti-procrastination/MCP, reminders/personalization, and this simplification/AI-Hub/Home design — zero `didalike`/`M<n>`)
- Delete: `docs/superpowers/**` (all old plans & old-named specs)
- Modify: `README.md` (plain product README: what Faro is, who it's for, features by theme, download, build from source, MCP/CLI quick start — zero `didalike`/`M<n>`)
- Modify: `DEVLOG.md` (reverse-chronological version changelog `0.8.0`, `0.7.0`, `0.6.0`… — zero `M<n>`, zero process jargon)
- Local gitignored artifacts: `release/FaroApp.exe`, `release/faro.exe`, `release/Faro-HyperOS4-arm64-release.apk` (delete old `release/dida.exe`)

**Interfaces:**
- Consumes: Tasks 1–8 complete.

- [ ] **Step 1: Reorganize docs into `docs/design/`, delete `docs/superpowers/`, rewrite `README.md` and `DEVLOG.md`**
- [ ] **Step 2: Run repository hygiene gate (`git grep`)**
  - Verify `git grep -iE "dida"` (excluding `Cargo.lock`, `package-lock.json`, and allowed `candidate`/`candidates`/`AiDumpCandidate`/`setCandidates`) returns **0 hits**!
  - Verify `git grep -E "\bM[0-9]\b" -- README.md DEVLOG.md docs/ apps/app/src crates/` returns **0 hits**!
- [ ] **Step 3: One-time local user data copy outside repo**
  - Copy `%APPDATA%\DidaLike` → `%APPDATA%\Faro` (renaming `dida.db*` → `faro.db*` inside destination if `%APPDATA%\Faro` doesn't already exist) and `%USERPROFILE%\.didalike` → `%USERPROFILE%\.faro` (if absent), leaving originals untouched as backup.
- [ ] **Step 4: Run ALL automated test suites + Release builds + Live checks**
  - Frontend (`apps/app`): `npx tsc --noEmit && npx vitest run && npm run build`
  - Rust (`--release --offline`): `cargo test -p faro-core`, `faro-ffi`, `faro-cli`, `faro-app --features custom-protocol`
  - Build Windows Release binaries (`FaroApp.exe`, `faro.exe`) → copy to `release/`, remove `release/dida.exe`; live-verify `FaroApp.exe --silent` against isolated temp `FARO_DB_PATH`/`FARO_IPC_FILE` (confirm `0` WebView2, Private `<= 11 MB`, `GET /health` `{"ok":true,"app":"faro"}`, live `POST /mcp` & `faro.exe mcp` return `serverInfo.name == "faro-mcp"` & exact `40` tools).
  - Build Android APK via `pwsh -NoProfile -ExecutionPolicy Bypass -File "scripts/build-android-apk.ps1"` → verify size `<= 13,631,488 B` (and at least 300 KB lighter than 13,628,552 B or well under 13 MiB), `apksigner verify --verbose`, single `lib/arm64-v8a/libfaro_app_lib.so`, exact `22 / 22` `Java_com_faro_app_FaroNativeBridge_native*` JNI symbols; copy to `release/Faro-HyperOS4-arm64-release.apk`.
  - Record exact verified metrics in `README.md` and `DEVLOG.md`.
- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "docs(release): clean up docs, README and 0.8.0 changelog after full verification"
```

---

### Task 10: Final Whole-Branch Review, Merge, Cleanup & GitHub Release `v0.8.0`

- [ ] **Step 1: Dispatch Final Whole-Branch Reviewer (`Model: "pro"`) over `main..HEAD` + SDD ledger deferred minors; run single final fix wave + scoped re-review if needed (rebuilding & re-verifying binaries if code changed)**
- [ ] **Step 2: Merge feature branch into `main` (`--no-ff`), re-verify tests on merged `main`, delete feature branch & SDD scratch workspace**
- [ ] **Step 3: Clean heavy intermediate build directories (`target/`, Android `build/`, `jniLibs/`, `.gradle/`, `apps/app/dist/`), preserving `release/` (`FaroApp.exe`, `faro.exe`, `Faro-HyperOS4-arm64-release.apk`)**
- [ ] **Step 4: Sync GitHub (`origin` URL → `https://github.com/hhhhhina/Faro.git`, push `main`, update repo description/topics, delete superseded `v0.7.0` release+tag, publish official `v0.8.0` "Faro 0.8.0" with the 3 final release binaries, verify via `gh release view v0.8.0`)**
