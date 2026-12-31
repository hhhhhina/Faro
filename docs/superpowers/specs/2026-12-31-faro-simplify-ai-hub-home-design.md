# Faro — Consolidation, AI Hub, Home Rebuild & Back Navigation (Design v2)

Date: 2026-12-31 · Status: approved · Size: project (5 phases)

## 1. Intent

Faro has grown by accretion: 7 sidebar entries plus hidden extras, 4 settings tabs with ~60 hand-built controls, three separate "AI-ish" surfaces, duplicate entry points for the same thing, and a repo that still reads like an AI-process dump under an old name. The owner wants it **lighter, unified and AI-first**, with AI as the headline.

The owner's asks, as decided:
1. No trace of the old name in the repo; plain product README; changelog with no milestone labels.
2. Lighter UI: reminder popup restyled, everything collapsible starts collapsed.
3. Much simpler add-task popup — fine control delegated to AI.
4. AI as headline (configuration and scheduling); **no chat box, no in-app AI network calls**.
5. Home rebuilt, complete but not scattered; adaptive bubbles; **both** a cockpit shell and a bubble shell.
6. Fast back navigation: mouse side buttons, phone edge-swipe.
7. (new) **Govern the whole feature set**: fewer places, one home per feature, fewer settings.

## 2. Governance principles (the rulebook every task follows)

1. **Four destinations, no more:** Today · Calendar · Focus · AI. Everything else is reached from inside them or from one History drawer.
2. **One home per feature.** A feature may be *summarised* elsewhere (a bubble) but is *operated* in exactly one place.
3. **Settings have three levels:** *Common* (≤ 5 visible controls per page), *Advanced* (collapsed, rendered generically), *AI-tuned* (any setting can be changed by an agent; the UI shows a "Ask AI to change…" shortcut instead of a bespoke editor).
4. **Single source of truth for settings:** Rust exposes a settings catalog (key, Chinese label, group, level, kind: bool / enum / range / text / list, constraints). The UI renders Advanced settings **from the catalog** with one generic renderer, MCP `get_settings`/`update_settings` expose the same descriptions to agents. Bespoke editors (template editor with variable pills, snooze list editor, defaults grid, calendar-sync grid, widget-style tweakers) are deleted.
5. **Defaults beat switches:** a switch that nobody needs to flip is removed or hidden under Advanced.
6. **No new tool unless unavoidable:** MCP net growth ≤ +2 tools.

## 3. Feature governance table

| Today | Decision | New home |
| --- | --- | --- |
| Sidebar: Tasks, Calendar, Eisenhower, Pomodoro, Wishes, Completed, Trash (+ Habits panel, Brain dump, Undo drawer, Settings) | **Merge** | 4 destinations + bottom: History, Settings |
| Inbox / Next 7 days / lists / tags views | **Fold** | scope filter in Today (segmented: Today · Inbox · 7 days · List▾ · Tag▾) |
| Eisenhower matrix | **Fold** | view toggle List ⇄ Matrix inside Today's task area |
| Pomodoro + stats | Keep | Focus (tab 1) |
| Habits (side panel) | **Move** | Focus (tab 2) + Today bubble (summary, check-in) |
| Wishes / reward pool | **Move**, de-emphasise | Focus (tab 3 "Rewards") + one Today bubble |
| Completed, Trash, Undo history | **Merge** | one History drawer, tabs: Done · Trash · Undo · AI activity |
| Brain dump modal + queue | **Merge into AI requests** | AI → Requests (kind "dump"); reuse the existing `brain_dump_queue` table (extend columns) — no new table |
| Module visibility toggles (`visible_modules`) | **Remove** | obsolete with 4 destinations |
| Desk calendar card (large/small number) | Keep | Today: "Date" bubble |
| Classification bar (lists/tags) | **Remove** | filter popover in Today header |
| Floating Pomodoro capsule, global quick-capture window | Keep | quick capture gets the same slim composer |
| Widget style tweakers (opacity/blur/size) | **Remove UI** | capsule keeps remembered position |
| Reminder channels: 6 booleans (popup/toast × master/soft/strong) | **Collapse in UI** | Common: one choice "Corner card · System notification · Both · Silent"; per-kind switches under Advanced (schema unchanged) |
| Sounds (7 presets, volume, custom file) | Keep, compact | Common: one row (preset · preview · volume); custom file import under Advanced |
| Templates, snooze presets, focus/break/icebreaker defaults, default priority/resistance/mode/time/list, auto-escalate | **AI-tuned / Advanced** | generic catalog renderer, collapsed |
| Android calendar sync (6 controls) | **Collapse** | Common: on/off + target calendar; rest Advanced |
| Appearance (≈18 controls) | **Collapse** | Common: light/dark · accent · glass style · motion level; Advanced: radius, density, font scale, ambient, wallpaper, sidebar mode |
| Settings tabs (Appearance / Desktop & reminders / Data & sync / AI & memory) | **Merge** | 3 pages: Appearance · Reminders · Data & sync. AI & memory moves into AI destination |
| Optional built-in `ai_provider` | Leave untouched | AI → Advanced; not extended |
| `dida` binary alias, legacy name paths | **Remove** | Phase 1 |

Result target: sidebar 7 → 4 (+2 utility), settings pages 4 → 3, visible settings controls ≈ 60 → ≈ 20 (rest generated/collapsed), `SettingsDesktopTab.tsx` (~2,160 lines) replaced by a small page + generic renderer.

## 4. Approaches (decisions already taken by the owner)
Rename: full rename, keep git history. Home: cockpit **and** bubbles, cockpit default. AI: external agent + AI Hub only. Composer: one input + inline chips + "More". Added by me: approval gate as one global write policy (not per-tool lists); back handling as app-level stack + overlay registry (no URL routing exists); settings governed by a catalog (one renderer instead of bespoke editors).

## 5. Phase 1 — Rename, repository hygiene, APK headroom

Replace every occurrence, word-boundary-aware. **Do not touch** `candidate`, `candidates`, `AiDumpCandidate`, `setCandidates`, `Candidate*` (they contain "dida").

| Old | New |
| --- | --- |
| crates `dida-core/ffi/cli/app`, lib `dida_app_lib` / `libdida_app_lib.so` | `faro-core/ffi/cli/app`, `faro_app_lib` / `libfaro_app_lib.so` |
| binary alias `dida.exe` | removed (`faro.exe`, `FaroApp.exe` only) |
| Android `com.didalike.app` (dirs, manifest, gradle, tauri identifier, proguard, buildSrc, JNI `Java_com_didalike_app_*`) | `com.faro.app`, `Java_com_faro_app_*` — still exactly 22 exports before Phase 3 changes |
| `DidaDb`, `DidaError`, `DidaExecutors`, `DidaNativeBridge`, `window.DidaAndroidBridge*` | `FaroDb`, `FaroError`, `FaroExecutors`, `FaroNativeBridge`, `window.FaroAndroidBridge*` |
| `dida://…`, `dida:open-view`, `dida:android-resume`, CSS `dida-*`, `X-Dida-Device-Id` | `faro://…`, `faro:open-view`, `faro:android-resume`, `faro-*`, `X-Faro-Device-Id` |
| env `DIDA_*` | `FARO_*` |
| `dida.db`, data dir `…\DidaLike`, WebDAV `/DidaLike/sync`, `.didaenc`, mDNS `_didalike._tcp.local.`, `didalike://`, KDF `didalike-pair-v1:`, keystore dir `~\.didalike` | `faro.db`, `…\Faro`, `/Faro/sync`, `.faroenc`, `_faro._tcp.local.`, `faro://` only, `faro-pair-v1:`, `~\.faro` |
| legacy-only code (old autostart key cleanup, `didalike://` parser, old data-dir fallback) | deleted |

Hygiene: migration files lose milestone tags (`0002_indexes_and_reminders.sql` …; confirm `db.rs` stores no file names); remove `M<number>` from tests, comments, docs, UI strings, file names; delete `docs/superpowers/plans/*`; specs move to `docs/design/` with clean names (this file too, at the end); README = plain product introduction (what it is, who for, features by theme, download, build from source, MCP/CLI quick start); DEVLOG = reverse-chronological changelog by version/date (`0.8.0`, `0.7.0`, …), no milestone numbers, no process jargon. GitHub: set remote URL to the new repo name, new description/topics, delete the superseded `v0.7.0` release+tag (its binaries carry the old package name), publish `v0.8.0` with `FaroApp.exe`, `faro.exe`, APK. Bump versions to `0.8.0`.

Acceptance: `git grep -iE dida` empty except allowed words; `git grep -E "\bM[0-9]\b"` empty in docs/README/DEVLOG/tests; Cargo.lock/package-lock regenerated clean; 22 JNI exports; all suites green.

Rulings (do not reopen): no in-code data migration (it would reintroduce the old name) — the controller copies the owner's data folder and keystore once, outside the repo; the phone installs the new package and restores a backup; history is kept.

**APK headroom:** the signed APK is ~2.9 KB under 13 MiB. Before adding features, free ≥ 300 KB (inspect APK contents; re-encode PNG/launcher art to WebP, drop desktop-only assets from the Android bundle, dead code/deps). Deleting the bespoke settings editors in Phase 2 also shrinks the bundle. Final APK ≤ 13,631,488 B.

## 6. Phase 2 — Structure and simplification

### 6.1 Navigation shell
Sidebar: Today · Calendar · Focus · AI, then History and Settings at the bottom. Mobile bottom bar mirrors it. `AppViewKey` shrinks accordingly; the old keys (`inbox`, `next7`, `list`, `tag`, `eisenhower`, `habits`, `wishes`, `completed`, `trash`) become scope/tab/drawer state, not routes. Focus page tabs: Timer · Habits · Rewards.

### 6.2 Settings
Three pages (Appearance · Reminders · Data & sync) — each shows Common controls then a collapsed "Advanced" rendered from the settings catalog (§2.4). `visible_modules` removed from schema consumers and UI (keep deserialising old values harmlessly until the next schema touch, but nothing reads it).

### 6.3 Collapse by default
One reusable `CollapsibleSection`; expanded state remembered per section id per device. Audit all existing `SmoothCollapse`/accordion/chevron uses (settings cards, task detail drawer: notes/subtasks/reminders/advanced, task groups: overdue/today/later/done, sidebar folders, History drawer, AI sections, composer More).

### 6.4 Reminder popup
≈360×190 (update Rust descriptor + test):
```
[bell]  Title (≤2 lines)                         [×]
        Body (1 line, muted) · 17:04 · List
[ ▶ Start focus 25′ ]  [ ✓ Done ]
 Snooze ▾    Try 5 min    Dismiss
```
Snooze presets live in the "Snooze ▾" menu (escalation hint only inside it, when enabled). Calmer glass, thinner border, quieter secondary actions; strong alerts add only a `transform/opacity` badge pulse. Soft auto-close bar, sound, templates, dynamic minutes keep working.

### 6.5 Add-task composer
One input; NLP fills date/time/priority/tags/list as **inline chips** (click a chip to edit just that field); "＋ Details" opens a collapsed More (reminder, repeat, resistance, custom reminder text, step 0, notes, subtasks). Trimmed popovers: date = today/tomorrow/next Monday/pick + time; reminder = on time/5/15/30/60 min before; priority cycles. The global quick-capture window uses the same slim composer.

### 6.6 Back navigation
`navigationStore`: view/scope history (back/forward) + LIFO overlay registry (`useBackHandler(open, close)` for every modal/drawer/popover). Back = close top overlay → else pop history → else do nothing (desktop) / move app to background (Android, never `finish()`). Inputs: mouse side buttons (`button 3/4`, `preventDefault`), `Alt+←/→`, small back/forward buttons in the title bar; if WebView2 swallows side buttons in the packaged build, add a native `WM_XBUTTONUP` hook that emits a Tauri event (builder verifies on a real build). Android: intercept the system back callback (gesture navigation uses it) in user-owned `MainActivity.kt` (not generated `WryActivity.kt`), call `window.__faroBack()`, unhandled → `moveTaskToBack(true)`; set `enableOnBackInvokedCallback`.

## 7. Phase 3 — AI Hub (headline)

The app never talks to a model; agents talk to Faro and the Hub makes it visible, controllable and safe. Destination "AI", sections all collapsible (Connection summary + Pending open by default):
1. **Connection** — host/MCP status, last agent seen (name from `initialize.clientInfo`, time, calls today), token scope + rotate, one-click copy of config snippets (Antigravity, Claude, Cursor, Codex, raw `faro mcp`), "copy prompt for my agent".
2. **Requests** — one line or template chips (plan today / plan this week / tidy inbox / change a setting / break this task down / raw dump); "Ask AI" buttons across the app attach context (selected tasks, date range, settings group). States: pending → claimed → done / rejected / cancelled with result summary and batch link. **Reuses `brain_dump_queue`** (extended) — the old Brain-dump modal disappears.
3. **Proposals** — under write policy `approve`, every write tool call is queued instead of applied; card shows human summary (+ before/after for task/schedule changes), Accept / Reject / Accept all; accepting replays atomically through the existing engine as a normal undo batch; a proposal that no longer applies is marked **stale** with the reason and never half-applies.
4. **Activity** — agent-made changes (undo batches filtered by source), per-batch undo (same data as History → AI activity).
5. **Policy** — `ai_write_policy: auto | approve` (default `auto`, so behaviour is unchanged until switched).
6. **Advanced** — memories and the untouched optional provider settings.

Data: migration `0008_ai_hub.sql` (device-local, never syncs): extend `brain_dump_queue` (`kind`, `status`, `context_json`, `result_summary`, `batch_id`, `claimed_at`, `done_at`), new `ai_proposals(id, request_id, tool, args_json, summary, status, created_at, decided_at, batch_id)`, `app_meta` keys `ai_write_policy`, `ai_last_seen`.

MCP/CLI: **net ≤ +2 tools** — `list_ai_inbox` (read; requests, dumps, proposals) and `act_ai_inbox` (write; `claim` | `complete` | `propose`); `list_brain_dumps` folds into the first. `get_focus_brief` adds `pending_requests`/`pending_proposals`. Gate: under `approve`, `handle_mcp_request_with_meta` queues `{tool,args}` for every write tool except `act_ai_inbox` (undo is gated too) and returns `{queued:true, proposal_id}`; secret/path rules re-checked at replay. CLI: `faro ai requests|proposals|accept|reject`. Update `skills/faro-agent/SKILL.md` (poll → claim → work → complete; expect `queued`) and all tool-count claims/tests. Android gets a compact read-only Activity page (no MCP host there).

Settings catalog (§2.4) also lands here for `get_settings` descriptions; the generic renderer is built in Phase 2.

## 8. Phase 4 — Home (Today)

Today = tasks + scope filter + list/matrix toggle, with one **widget set** rendered by two **shells** (`home_layout: cockpit | bubbles`, default cockpit, device-local with bubble order, switch in the home header).

Widgets: **Date** (desk calendar, compact), **Focus hero** (running session or next task + countdown + start/done), **Timeline** (today's schedule with now-line → calendar day view), **Tasks** (composer + grouped list, only Today group open), **Habits**, **Rewards**, **AI** (connection dot, pending requests/proposals, "Ask AI to plan today").
```
┌ status strip: date · todo · habits x/y · focus h · AI ● ┐
├ Focus hero (large)        │ Date + Timeline            ┤
├ Tasks (main, scrolls)     │ bubbles: habits·rewards·AI │
└────────────────────────────────────────────────────────┘
```
Secondary widgets are **adaptive bubbles**: icon-only when empty, compact summary when they have a little to say, expanded when actionable or pinned — derived from content + available space (ResizeObserver), never from animation loops. Bubbles shell: same widgets in a CSS-grid treemap; size S/M/L from a content weight (overdue count, pending AI items, running focus…); drag-to-reorder with pointer + transform only; order persisted; FLIP layout animation (`transform/opacity`). When scope ≠ Today the Tasks widget takes the full width (side bubbles hide). Responsive: ≥1100 px two columns; 700–1100 one column + bubble row; <700 (phone) stacked with a horizontally scrollable bubble row. Reduced motion and `animation_level` respected.

## 9. Phase 5 — Docs, release, verification
Docs/README/DEVLOG per §5, release `v0.8.0`, local data copy, then full suites; Windows build (`--silent`: 0 WebView2, Private ≤ 11 MB, live `/mcp` tool count); Android build (≤ 13,631,488 B, v2 verify, single `.so`, JNI count); push.

## 10. Constraints carried over
Secrets never readable/writable via MCP; sync isolation (AI Hub tables, device settings, layout never sync); async window commands on Windows; GPU-only motion, zero idle rAF/Canvas; offline-first; no new npm packages unless justified (builder reports).

## 11. Left to the builder
Visual tokens and copy; widget-weight tuning; per-tool proposal summaries; catalog field list and renderer details; WebView2 side-button workaround; Android predictive-back details; exact collapsible inventory; APK trimming choices; which old tests are deleted with the bespoke editors (tests for removed UI go, behaviour tests for kept logic stay).

## 12. Calls I made (owner may veto)
Cockpit default; policy default `auto`; AI tables device-local; AI Hub desktop-first with read-only Activity on Android; plans deleted, specs renamed; no in-code data migration; `v0.7.0` release deleted and replaced; Eisenhower, Inbox/7-days/lists/tags folded into Today; Habits and Rewards moved under Focus; Completed/Trash/Undo merged into one History drawer; bespoke settings editors replaced by a catalog-driven generic renderer; reminder channel switches collapsed to one Common choice; queued proposal that no longer applies is marked stale; undo is gated by the approve policy; Android installs the new package side by side.
