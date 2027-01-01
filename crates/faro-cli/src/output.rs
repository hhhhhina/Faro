use std::io::{self, Write};

use serde_json::Value;

use faro_core::{CliEnvelope, IpcExecOutcome};

use crate::commands::OutputKind;

pub fn write_outcome(outcome: &IpcExecOutcome, json_mode: bool, kind: OutputKind) {
    if json_mode {
        write_json(&outcome.envelope);
        return;
    }

    if !outcome.envelope.ok {
        let mut msg = String::new();
        if let Some(err) = outcome.envelope.error.as_deref() {
            msg.push_str(&format!("Error: {err}\n"));
        }
        for c in &outcome.envelope.conflicts {
            msg.push_str(&format!(
                "  Conflict: {} ({}) [{}..{}]\n",
                c.existing_title, c.existing_task_id, c.overlap_start, c.overlap_end
            ));
        }
        let _ = io::stderr().write_all(msg.as_bytes());
        let _ = io::stderr().flush();
        return;
    }

    let text = format_human(&outcome.envelope, kind);
    let _ = io::stdout().write_all(text.as_bytes());
    let _ = io::stdout().flush();
}

pub fn write_error(message: &str, json_mode: bool) {
    if json_mode {
        let env: CliEnvelope<Value> = CliEnvelope::err_msg(message);
        write_json(&env);
    } else {
        let line = format!("Error: {message}\n");
        let _ = io::stderr().write_all(line.as_bytes());
        let _ = io::stderr().flush();
    }
}

fn write_json(envelope: &CliEnvelope<Value>) {
    if let Ok(mut serialized) = serde_json::to_vec(envelope) {
        serialized.push(b'\n');
        let _ = io::stdout().write_all(&serialized);
        let _ = io::stdout().flush();
    }
}

fn format_human(env: &CliEnvelope<Value>, kind: OutputKind) -> String {
    let mut out = String::new();
    let Some(data) = env.data.as_ref() else {
        return out;
    };

    match kind {
        OutputKind::Agenda => {
            let from = data["from"].as_str().unwrap_or("");
            let to = data["to"].as_str().unwrap_or("");
            out.push_str(&format!("Agenda ({from} .. {to})\n"));
            if let Some(items) = data["scheduled_items"].as_array() {
                for item in items {
                    let start = item["start_at_local"]
                        .as_str()
                        .unwrap_or_else(|| item["start_date"].as_str().unwrap_or(""));
                    let title = item["title"].as_str().unwrap_or("");
                    let status = item["status"].as_str().unwrap_or("todo");
                    out.push_str(&format!("  [{status}] {start}  {title}\n"));
                }
            }
            if let Some(items) = data["all_day_items"].as_array() {
                for item in items {
                    let date = item["start_date"].as_str().unwrap_or("");
                    let title = item["title"].as_str().unwrap_or("");
                    let status = item["status"].as_str().unwrap_or("todo");
                    out.push_str(&format!("  [{status}] {date} (all-day)  {title}\n"));
                }
            }
        }
        OutputKind::TaskList => {
            if let Some(tasks) = data.as_array() {
                for t in tasks {
                    let id = t["id"].as_str().unwrap_or("");
                    let title = t["title"].as_str().unwrap_or("");
                    let status = t["status"].as_str().unwrap_or("todo");
                    let prio = t["priority"].as_str().unwrap_or("none");
                    out.push_str(&format!("[{status}] ({prio}) {title}  [{id}]\n"));
                }
            }
        }
        OutputKind::TaskShow => {
            let id = data["id"].as_str().unwrap_or("");
            let title = data["title"].as_str().unwrap_or("");
            let status = data["status"].as_str().unwrap_or("todo");
            let prio = data["priority"].as_str().unwrap_or("none");
            out.push_str(&format!("{title}\n  id: {id}\n  status: {status}\n  priority: {prio}\n"));
            if let Some(sd) = data["start_date"].as_str() {
                out.push_str(&format!("  start_date: {sd}\n"));
            }
        }
        OutputKind::Tags => {
            if let Some(tags) = data.as_array() {
                for tag in tags {
                    let name = tag["name"].as_str().unwrap_or("");
                    let count = tag["task_count"].as_i64().unwrap_or(0);
                    out.push_str(&format!("#{name} ({count})\n"));
                }
            }
        }
        OutputKind::FreeSlots => {
            if let Some(slots) = data.as_array() {
                for slot in slots {
                    let start = slot["start_at_local"].as_str().unwrap_or("");
                    let end = slot["end_at_local"].as_str().unwrap_or("");
                    let mins = slot["duration_minutes"].as_u64().unwrap_or(0);
                    out.push_str(&format!("{start} -> {end} ({mins}m)\n"));
                }
            }
        }
        OutputKind::HabitsStatus => {
            if let Some(items) = data.as_array() {
                for item in items {
                    let name = item["habit"]["name"].as_str().unwrap_or("");
                    let count = item["today_count"].as_u64().unwrap_or(0);
                    let target = item["habit"]["target_count"].as_u64().unwrap_or(1);
                    let streak = item["current_streak"].as_u64().unwrap_or(0);
                    let done = if item["completed"].as_bool().unwrap_or(false) {
                        "done"
                    } else {
                        "todo"
                    };
                    out.push_str(&format!("[{done}] {name} {count}/{target} (streak {streak})\n"));
                }
            }
        }
        OutputKind::FocusStats => {
            let count = data["session_count"].as_u64().unwrap_or(0);
            let total = data["total_duration_sec"].as_i64().unwrap_or(0);
            out.push_str(&format!("Focus: {count} sessions, {total}s total\n"));
        }
        OutputKind::Mutation | OutputKind::Batch => {
            let dry = data["dry_run"].as_bool().unwrap_or(false);
            let prefix = if dry { "Dry-run OK" } else { "OK" };
            if let Some(bid) = env.batch_id.as_deref() {
                out.push_str(&format!("{prefix} (batch_id={bid})\n"));
            } else {
                out.push_str(&format!("{prefix}\n"));
            }
            if let Some(id) = data["id"].as_str() {
                out.push_str(&format!("  task_id: {id}\n"));
            }
            if let Some(applied) = data["applied_ids"].as_array() {
                out.push_str(&format!("  applied: {}\n", applied.len()));
            }
        }
        OutputKind::Undo => {
            let bid = data["batch_id"].as_str().unwrap_or("");
            let restored = data["restored_task_count"].as_u64().unwrap_or(0);
            out.push_str(&format!("Undone batch {bid} (restored {restored} tasks)\n"));
        }
        OutputKind::History => {
            if let Some(entries) = data.as_array() {
                for entry in entries {
                    let bid = entry["batch_id"].as_str().unwrap_or("");
                    let summary = entry["summary"].as_str().unwrap_or("");
                    let state = if entry["undone_at"].is_null() {
                        "active"
                    } else {
                        "undone"
                    };
                    out.push_str(&format!("[{state}] {bid}  {summary}\n"));
                }
            }
        }
        OutputKind::BackupExport => {
            if let Some(path) = data["path"].as_str() {
                let bytes = data["bytes"].as_u64().unwrap_or(0);
                out.push_str(&format!("Exported backup to {path} ({bytes} bytes)\n"));
            } else if let Some(raw) = data["json"].as_str() {
                out.push_str(raw);
                if !raw.ends_with('\n') {
                    out.push('\n');
                }
            }
        }
        OutputKind::BackupRestore => {
            let folders = data["folders"].as_u64().unwrap_or(0);
            let lists = data["lists"].as_u64().unwrap_or(0);
            let tasks = data["tasks"].as_u64().unwrap_or(0);
            let habits = data["habits"].as_u64().unwrap_or(0);
            let habit_logs = data["habit_logs"].as_u64().unwrap_or(0);
            let focus = data["focus_sessions"].as_u64().unwrap_or(0);
            let theme = data["theme_restored"].as_bool().unwrap_or(false);
            out.push_str(&format!(
                "Restored backup: folders={folders}, lists={lists}, tasks={tasks}, habits={habits}, habit_logs={habit_logs}, focus_sessions={focus}, theme_restored={theme}\n"
            ));
        }
        OutputKind::ImportPreview => {
            let fmt = data["format"].as_str().unwrap_or("unknown");
            let total = data["total_items"].as_u64().unwrap_or(0);
            let subtasks = data["subtask_count"].as_u64().unwrap_or(0);
            let dups = data["duplicate_count"].as_u64().unwrap_or(0);
            out.push_str(&format!(
                "Preview ({fmt}): total={total}, subtasks={subtasks}, duplicates={dups}\n"
            ));
            if let Some(lists) = data["list_names"].as_array() {
                if !lists.is_empty() {
                    let names: Vec<&str> = lists.iter().filter_map(|v| v.as_str()).collect();
                    out.push_str(&format!("  lists: {}\n", names.join(", ")));
                }
            }
        }
        OutputKind::ImportResult => {
            let lists = data["imported_lists"].as_u64().unwrap_or(0);
            let tasks = data["imported_tasks"].as_u64().unwrap_or(0);
            let subtasks = data["imported_subtasks"].as_u64().unwrap_or(0);
            let skipped = data["skipped_duplicates"].as_u64().unwrap_or(0);
            out.push_str(&format!(
                "Imported: lists={lists}, tasks={tasks}, subtasks={subtasks}, skipped_duplicates={skipped}\n"
            ));
        }
        OutputKind::SyncStatus => {
            let dev_id = data["device_id"].as_str().unwrap_or("");
            let fp = data["vault_fingerprint"].as_str().unwrap_or("");
            let seq = data["latest_seq"].as_i64().unwrap_or(0);
            let paired_cnt = data["paired_devices_count"].as_u64().unwrap_or(0);
            out.push_str(&format!("Device ID: {dev_id}\n"));
            out.push_str(&format!("Vault fingerprint: {fp}\n"));
            out.push_str(&format!("Latest seq: {seq}\n"));
            out.push_str(&format!("Paired devices: {paired_cnt}\n"));
            if data["lan_client"]["paired"].as_bool().unwrap_or(false) {
                let host_addr = data["lan_client"]["host_addr"].as_str().unwrap_or("");
                let host_id = data["lan_client"]["host_device_id"].as_str().unwrap_or("");
                out.push_str(&format!("LAN client: paired ({host_addr}, host={host_id})\n"));
            } else {
                out.push_str("LAN client: not paired\n");
            }
            let wd = &data["webdav"];
            let wd_state = if wd["enabled"].as_bool().unwrap_or(false) {
                "enabled"
            } else {
                "disabled"
            };
            let wd_url = wd["base_url"].as_str().unwrap_or("");
            let wd_root = wd["remote_root"].as_str().unwrap_or("");
            let wd_pw = if wd["has_password"].as_bool().unwrap_or(false) {
                "set"
            } else {
                "unset"
            };
            out.push_str(&format!(
                "WebDAV: {wd_state} (url={wd_url}, root={wd_root}, password={wd_pw})\n"
            ));
            if let Some(ts) = wd["last_sync_at"].as_i64() {
                out.push_str(&format!("  last_sync_at: {ts}\n"));
            }
            if let Some(err) = wd["last_error"].as_str() {
                out.push_str(&format!("  last_error: {err}\n"));
            }
        }
        OutputKind::SyncRecoveryHint => {
            let fp = data["vault_fingerprint"].as_str().unwrap_or("");
            let hint = data["hint"].as_str().unwrap_or(
                "Pass --show to reveal the recovery code, or --import <CODE> to import an existing recovery code.",
            );
            out.push_str(&format!("Vault fingerprint: {fp}\n{hint}\n"));
        }
        OutputKind::SyncRecoveryExport => {
            let fp = data["vault_fingerprint"].as_str().unwrap_or("");
            let code = data["recovery_code"].as_str().unwrap_or("");
            out.push_str(&format!("Vault fingerprint: {fp}\nRecovery code: {code}\n"));
        }
        OutputKind::SyncRecoveryImport => {
            let fp = data["vault_fingerprint"].as_str().unwrap_or("");
            out.push_str(&format!("Imported vault key (fingerprint: {fp})\n"));
        }
        OutputKind::SyncDevicesList => {
            if let Some(devices) = data.as_array() {
                if devices.is_empty() {
                    out.push_str("No paired devices.\n");
                } else {
                    for dev in devices {
                        let state = if dev["revoked_at"].is_null() {
                            "active"
                        } else {
                            "revoked"
                        };
                        let name = dev["device_name"].as_str().unwrap_or("");
                        let platform = dev["platform"].as_str().unwrap_or("");
                        let id = dev["device_id"].as_str().unwrap_or("");
                        let seq = dev["last_sync_seq"].as_i64().unwrap_or(0);
                        out.push_str(&format!(
                            "[{state}] {name} ({platform})  id={id}  last_sync_seq={seq}\n"
                        ));
                    }
                }
            }
        }
        OutputKind::SyncDeviceRevoke => {
            let id = data["device_id"].as_str().unwrap_or("");
            if data["revoked"].as_bool().unwrap_or(false) {
                out.push_str(&format!("Revoked device {id}\n"));
            } else {
                out.push_str(&format!("Device {id} was not active or not found\n"));
            }
        }
        OutputKind::SyncLanPair => {
            let host_id = data["host_device_id"].as_str().unwrap_or("");
            let host_addr = data["host_addr"].as_str().unwrap_or("");
            let fp = data["vault_fingerprint"].as_str().unwrap_or("");
            out.push_str(&format!(
                "Paired with LAN host {host_id} ({host_addr}), vault fingerprint: {fp}\n"
            ));
        }
        OutputKind::SyncLanSync => {
            let host_id = data["host_device_id"].as_str().unwrap_or("");
            let pushed = data["pushed_ops"].as_u64().unwrap_or(0);
            let pulled = data["pulled_ops"].as_u64().unwrap_or(0);
            let applied = data["applied_ops"].as_u64().unwrap_or(0);
            let skipped = data["skipped_duplicates"].as_u64().unwrap_or(0);
            let latest = data["latest_host_seq"].as_i64().unwrap_or(0);
            out.push_str(&format!(
                "LAN sync OK (host={host_id}): pushed={pushed}, pulled={pulled}, applied={applied}, skipped={skipped}, latest_host_seq={latest}\n"
            ));
        }
        OutputKind::SyncLanDiscover => {
            if let Some(hosts) = data.as_array() {
                if hosts.is_empty() {
                    out.push_str("No LAN sync hosts discovered.\n");
                } else {
                    for h in hosts {
                        let name = h["host_name"].as_str().unwrap_or("");
                        let id = h["host_device_id"].as_str().unwrap_or("");
                        let port = h["port"].as_u64().unwrap_or(0);
                        let addr = h["addresses"]
                            .as_array()
                            .and_then(|arr| arr.first())
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        out.push_str(&format!("{name} ({id})  {addr}:{port}\n"));
                    }
                }
            }
        }
        OutputKind::SyncWebDavConfig => {
            let enabled = data["enabled"].as_bool().unwrap_or(false);
            let url = data["base_url"].as_str().unwrap_or("");
            let username = data["username"].as_str().unwrap_or("");
            let has_pw = data["has_password"].as_bool().unwrap_or(false);
            let root = data["remote_root"].as_str().unwrap_or("");
            let interval = data["auto_sync_interval_sec"].as_u64().unwrap_or(0);
            out.push_str(&format!(
                "WebDAV config saved: enabled={enabled}, url={url}, username={username}, has_password={has_pw}, root={root}, interval={interval}s\n"
            ));
        }
        OutputKind::SyncWebDavTest => {
            let url = data["base_url"].as_str().unwrap_or("");
            let root = data["remote_root"].as_str().unwrap_or("");
            out.push_str(&format!("WebDAV connection OK ({url}, root={root})\n"));
        }
        OutputKind::SyncNow => {
            if data["lan"].is_object() {
                let l = &data["lan"];
                out.push_str(&format!(
                    "LAN: pushed={}, pulled={}, applied={}, skipped={}\n",
                    l["pushed_ops"].as_u64().unwrap_or(0),
                    l["pulled_ops"].as_u64().unwrap_or(0),
                    l["applied_ops"].as_u64().unwrap_or(0),
                    l["skipped_duplicates"].as_u64().unwrap_or(0),
                ));
            }
            if data["webdav"].is_object() {
                let w = &data["webdav"];
                out.push_str(&format!(
                    "WebDAV: uploaded_ops={}, downloaded_chunks={}, applied_ops={}, skipped={}\n",
                    w["uploaded_ops"].as_u64().unwrap_or(0),
                    w["downloaded_chunks"].as_u64().unwrap_or(0),
                    w["applied_ops"].as_u64().unwrap_or(0),
                    w["skipped_duplicates"].as_u64().unwrap_or(0),
                ));
            }
        }
        OutputKind::AgentBrief => {
            let brief = data["brief_text"].as_str().unwrap_or("");
            out.push_str(&format!("{brief}\n"));
            if let Some(focus) = data["focus_tasks"].as_array() {
                for t in focus {
                    let title = t["title"].as_str().unwrap_or("");
                    let res = t["resistance_level"].as_str().unwrap_or("l1");
                    let id = t["id"].as_str().unwrap_or("");
                    out.push_str(&format!("  [focus/{res}] {title}  [{id}]\n"));
                }
            }
            if let Some(stuck) = data["stuck_tasks"].as_array() {
                for t in stuck {
                    let title = t["title"].as_str().unwrap_or("");
                    let days = t["postpone_days"].as_i64().unwrap_or(0);
                    let id = t["id"].as_str().unwrap_or("");
                    out.push_str(&format!("  [stuck +{days}d] {title}  [{id}]\n"));
                }
            }
        }
        OutputKind::TaskAttachPrep => {
            let id = data["id"].as_str().unwrap_or("");
            let title = data["title"].as_str().unwrap_or("");
            let res = data["resistance_level"].as_str().unwrap_or("l1");
            if let Some(bid) = env.batch_id.as_deref() {
                out.push_str(&format!("Prep attached to {title} ({res}) [{id}] (batch_id={bid})\n"));
            } else {
                out.push_str(&format!("Prep attached to {title} ({res}) [{id}]\n"));
            }
        }
        OutputKind::TaskDiagnose => {
            let id = data["id"].as_str().unwrap_or("");
            let title = data["title"].as_str().unwrap_or("");
            let step0 = data["micro_step_0"].as_str().unwrap_or("");
            let waiting = data["waiting_reason"].as_str().unwrap_or("");
            out.push_str(&format!("Diagnosed {title} [{id}]"));
            if !waiting.is_empty() {
                out.push_str(&format!("  waiting={waiting}"));
            }
            if !step0.is_empty() {
                out.push_str(&format!("  step0={step0}"));
            }
            out.push('\n');
        }
        OutputKind::EconomySummary => {
            let spend = data["spend_balance"].as_i64().unwrap_or(0);
            let dream = data["dream_balance"].as_i64().unwrap_or(0);
            let hold = data["pending_hold_balance"].as_i64().unwrap_or(0);
            let wip = data["wip_open_count"].as_i64().unwrap_or(0);
            let t3_pct = data["t3_progress_pct"].as_u64().unwrap_or(0);
            out.push_str(&format!(
                "Spend: {spend} | Dream: {dream} | LootBag: {hold} | WIP: {wip} | T3: {t3_pct}%\n"
            ));
        }
        OutputKind::WishList => {
            if let Some(wishes) = data.as_array() {
                for w in wishes {
                    let tier = w["tier"].as_str().unwrap_or("");
                    let status = w["status"].as_str().unwrap_or("");
                    let title = w["title"].as_str().unwrap_or("");
                    let cost = w["cost"].as_i64().unwrap_or(0);
                    let id = w["id"].as_str().unwrap_or("");
                    out.push_str(&format!("[{tier}/{status}] {title} ({cost})  [{id}]\n"));
                }
            }
        }
        OutputKind::WishCreate => {
            let id = data["id"].as_str().unwrap_or("");
            let tier = data["tier"].as_str().unwrap_or("");
            let title = data["title"].as_str().unwrap_or("");
            let cost = data["cost"].as_i64().unwrap_or(0);
            out.push_str(&format!("Created wish [{tier}] {title} ({cost}) [{id}]\n"));
        }
        OutputKind::WishRedeem => {
            let title = data["wish"]["title"].as_str().unwrap_or("");
            let spend = data["summary"]["spend_balance"].as_i64().unwrap_or(0);
            let dream = data["summary"]["dream_balance"].as_i64().unwrap_or(0);
            out.push_str(&format!("Redeemed wish: {title} (spend={spend}, dream={dream})\n"));
        }
        OutputKind::MemoryList => {
            if let Some(items) = data.as_array() {
                for m in items {
                    let topic = m["topic"].as_str().unwrap_or("");
                    let summary = m["summary"].as_str().unwrap_or("");
                    let src = m["source_agent"].as_str().unwrap_or("");
                    let muted = if m["muted"].as_bool().unwrap_or(false) {
                        "muted"
                    } else {
                        "active"
                    };
                    out.push_str(&format!("[{muted}] {topic} ({src}): {summary}\n"));
                }
            }
        }
        OutputKind::MemoryUpsert => {
            let topic = data["topic"].as_str().unwrap_or("");
            let id = data["id"].as_str().unwrap_or("");
            out.push_str(&format!("Saved memory '{topic}' [{id}]\n"));
        }
        OutputKind::DumpAdd => {
            let id = data["id"].as_str().unwrap_or("");
            let status = data["status"].as_str().unwrap_or("pending");
            out.push_str(&format!("Added brain dump [{status}] {id}\n"));
        }
        OutputKind::DumpList => {
            if let Some(items) = data.as_array() {
                for d in items {
                    let id = d["id"].as_str().unwrap_or("");
                    let status = d["status"].as_str().unwrap_or("");
                    let text = d["raw_text"].as_str().unwrap_or("");
                    out.push_str(&format!("[{status}] {id}  {text}\n"));
                }
            }
        }
        OutputKind::DumpResolve => {
            let id = data["dump"]["id"].as_str().unwrap_or("");
            let count = data["tasks"].as_array().map(|a| a.len()).unwrap_or(0);
            let dup = data["already_processed"].as_bool().unwrap_or(false);
            if dup {
                out.push_str(&format!("Brain dump {id} already processed ({count} tasks)\n"));
            } else if let Some(bid) = env.batch_id.as_deref() {
                out.push_str(&format!(
                    "Resolved brain dump {id} -> {count} tasks (batch_id={bid})\n"
                ));
            } else {
                out.push_str(&format!("Resolved brain dump {id} -> {count} tasks\n"));
            }
        }
        OutputKind::Settings => {
            if let Some(bid) = env.batch_id.as_deref() {
                out.push_str(&format!("Settings updated (batch_id={bid})\n"));
            }
            if let Ok(pretty) = serde_json::to_string_pretty(data) {
                out.push_str(&pretty);
                out.push('\n');
            }
        }
        OutputKind::ListsList => {
            if let Some(lists) = data["lists"].as_array() {
                for l in lists {
                    let id = l["id"].as_str().unwrap_or("");
                    let name = l["name"].as_str().unwrap_or("");
                    let color = l["color"].as_str().unwrap_or("-");
                    out.push_str(&format!("{name} (color={color})  [{id}]\n"));
                }
            }
        }
        OutputKind::ListItem => {
            let id = data["id"].as_str().unwrap_or("");
            let name = data["name"].as_str().unwrap_or("");
            let color = data["color"].as_str().unwrap_or("-");
            out.push_str(&format!("List: {name} (color={color}) [{id}]\n"));
        }
        OutputKind::ListDelete => {
            let id = data["id"].as_str().unwrap_or("");
            out.push_str(&format!("Deleted list [{id}]\n"));
        }
        OutputKind::HabitsList => {
            if let Some(habits) = data["habits"].as_array() {
                for h in habits {
                    let id = h["id"].as_str().unwrap_or("");
                    let name = h["name"].as_str().unwrap_or("");
                    let section = h["section"].as_str().unwrap_or("anytime");
                    let target = h["target_count"].as_u64().unwrap_or(1);
                    let arch = if h["is_archived"].as_bool().unwrap_or(false) {
                        "archived"
                    } else {
                        "active"
                    };
                    out.push_str(&format!("[{arch}/{section}] {name} (target {target})  [{id}]\n"));
                }
            }
        }
        OutputKind::HabitItem => {
            let id = data["id"].as_str().unwrap_or("");
            let name = data["name"].as_str().unwrap_or("");
            let arch = if data["is_archived"].as_bool().unwrap_or(false) {
                "archived"
            } else {
                "active"
            };
            out.push_str(&format!("Habit [{arch}]: {name} [{id}]\n"));
        }
        OutputKind::HabitCheckin => {
            let name = data["habit"]["name"].as_str().unwrap_or("");
            let count = data["today_count"].as_u64().unwrap_or(0);
            let target = data["habit"]["target_count"].as_u64().unwrap_or(1);
            let streak = data["current_streak"].as_u64().unwrap_or(0);
            out.push_str(&format!("Checked in {name}: {count}/{target} (streak {streak})\n"));
        }
        OutputKind::TaskRestore => {
            let id = data["id"].as_str().unwrap_or("");
            let title = data["task"]["title"].as_str().unwrap_or("");
            out.push_str(&format!("Restored task: {title} [{id}]\n"));
        }
        OutputKind::AiStatus => {
            let policy = data["write_policy"].as_str().unwrap_or("auto");
            let tools = data["tool_count"].as_u64().unwrap_or(0);
            let reqs = data["pending_requests"].as_u64().unwrap_or(0);
            let props = data["pending_proposals"].as_u64().unwrap_or(0);
            out.push_str(&format!(
                "AI Hub: policy={policy}, tools={tools}, pending_requests={reqs}, pending_proposals={props}\n"
            ));
            if let Some(seen) = data.get("last_seen").and_then(Value::as_object) {
                let agent = seen.get("agent_name").and_then(Value::as_str).unwrap_or("mcp");
                let calls = seen.get("calls_today").and_then(Value::as_u64).unwrap_or(0);
                out.push_str(&format!("  Last seen: {agent} (calls_today={calls})\n"));
            }
        }
        OutputKind::AiPolicy => {
            let policy = data["write_policy"].as_str().unwrap_or("auto");
            out.push_str(&format!("AI write policy: {policy}\n"));
        }
        OutputKind::AiRequests => {
            if let Some(items) = data.as_array() {
                for item in items {
                    let id = item["id"].as_str().unwrap_or("");
                    let status = item["status"].as_str().unwrap_or("");
                    let kind = item["kind"].as_str().unwrap_or("request");
                    let text = item["text"].as_str().unwrap_or("");
                    out.push_str(&format!("[{kind}/{status}] {text}  [{id}]\n"));
                }
            }
        }
        OutputKind::AiRequestItem => {
            let id = data["id"].as_str().unwrap_or("");
            let status = data["status"].as_str().unwrap_or("");
            let text = data["text"].as_str().unwrap_or("");
            out.push_str(&format!("AI request [{status}]: {text}  [{id}]\n"));
        }
        OutputKind::AiProposals => {
            if let Some(items) = data.as_array() {
                for item in items {
                    let id = item["id"].as_str().unwrap_or("");
                    let status = item["status"].as_str().unwrap_or("");
                    let tool = item["tool"].as_str().unwrap_or("");
                    let summary = item["summary"].as_str().unwrap_or("");
                    out.push_str(&format!("[{status}] ({tool}) {summary}  [{id}]\n"));
                }
            }
        }
        OutputKind::AiProposalItem => {
            let proposal = data.get("proposal").unwrap_or(data);
            let id = proposal["id"].as_str().unwrap_or("");
            let status = proposal["status"].as_str().unwrap_or("");
            let summary = proposal["summary"].as_str().unwrap_or("");
            out.push_str(&format!("AI proposal [{status}]: {summary}  [{id}]\n"));
            if let Some(reason) = proposal["stale_reason"].as_str() {
                out.push_str(&format!("  Reason: {reason}\n"));
            }
        }
        OutputKind::AiAcceptAll => {
            let accepted = data["accepted"].as_u64().unwrap_or(0);
            let stale = data["stale"].as_u64().unwrap_or(0);
            out.push_str(&format!("Accepted {accepted} proposal(s), marked {stale} stale.\n"));
        }
    }

    for c in &env.conflicts {
        out.push_str(&format!(
            "  Warning conflict: {} ({}) [{}..{}]\n",
            c.existing_title, c.existing_task_id, c.overlap_start, c.overlap_end
        ));
    }
    for w in &env.warnings {
        out.push_str(&format!("  Warning: {w}\n"));
    }

    out
}
