use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "faro-cli-{prefix}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn faro_bin() -> &'static str {
    env!("CARGO_BIN_EXE_faro")
}

fn run_faro(
    args: &[&str],
    envs: &[(&str, &str)],
    stdin_bytes: Option<&[u8]>,
) -> (Output, Duration) {
    let mut cmd = Command::new(faro_bin());
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    cmd.env_remove("FARO_IPC_FILE");
    cmd.env_remove("FARO_DB_PATH");
    for (k, v) in envs {
        cmd.env(k, v);
    }

    let start = Instant::now();
    let mut child = cmd.spawn().expect("spawn faro binary");
    if let Some(bytes) = stdin_bytes {
        child
            .stdin
            .as_mut()
            .expect("stdin pipe")
            .write_all(bytes)
            .expect("write stdin");
    }
    let output = child.wait_with_output().expect("wait for faro");
    (output, start.elapsed())
}

fn parse_json(output: &Output) -> Value {
    let text = String::from_utf8(output.stdout.clone()).expect("stdout must be valid UTF-8");
    serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("invalid JSON stdout ({e}): {text:?}, stderr: {}", String::from_utf8_lossy(&output.stderr)))
}

fn closed_ephemeral_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);
    port
}

fn read_http_request(stream: &mut TcpStream) -> (String, String, Vec<(String, String)>, String) {
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("set read timeout");
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).expect("read request");
        if n == 0 {
            panic!("unexpected EOF reading request headers");
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let header_str = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = header_str.split("\r\n");
    let request_line = lines.next().unwrap_or_default().to_string();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let mut headers = Vec::new();
    let mut content_length = 0usize;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "content-length" {
                content_length = val.parse().unwrap_or(0);
            }
            headers.push((key, val));
        }
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut chunk).expect("read request body");
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_length);
    (
        method,
        path,
        headers,
        String::from_utf8(body).expect("utf-8 body"),
    )
}

fn write_http_json(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).expect("write response");
    stream.flush().expect("flush response");
}

#[test]
fn stale_ipc_file_falls_back_to_direct_sqlite_and_batch_undo_roundtrips_chinese() {
    let tmp = TempDir::new("stale-ipc");
    let db_path = tmp.path().join("faro.db");
    let ipc_path = tmp.path().join("ipc.json");
    let closed_port = closed_ephemeral_port();
    std::fs::write(
        &ipc_path,
        serde_json::to_string(&json!({
            "port": closed_port,
            "token": "stale-token",
            "pid": 999999
        }))
        .unwrap(),
    )
    .unwrap();

    let db_str = db_path.to_str().unwrap();
    let ipc_str = ipc_path.to_str().unwrap();
    let envs = [("FARO_IPC_FILE", ipc_str)];

    // Warm up OS loader / AV scan on freshly linked debug binary before timing IPC fallback.
    let _ = run_faro(&["--version"], &[], None);

    let batch_payload = json!([
        {
            "op": "add",
            "title": "周报复盘",
            "start_date": "2026-12-25",
            "start_at": "2026-12-25T14:00:00+08:00",
            "end_at": "2026-12-25T15:30:00+08:00",
            "priority": "high",
            "tags": ["复盘"]
        }
    ]);
    let payload_bytes = serde_json::to_vec(&batch_payload).unwrap();

    let (batch_out, elapsed) = run_faro(
        &["--db", db_str, "--json", "batch", "--stdin"],
        &envs,
        Some(&payload_bytes),
    );
    assert_eq!(
        batch_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&batch_out.stderr)
    );
    assert!(
        batch_out.stderr.is_empty(),
        "expected no stderr noise on stale IPC fallback, got: {}",
        String::from_utf8_lossy(&batch_out.stderr)
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "stale IPC fallback took too long: {elapsed:?}"
    );
    let batch_json = parse_json(&batch_out);
    assert_eq!(batch_json["ok"], true);
    let batch_id = batch_json["batch_id"]
        .as_str()
        .expect("batch_id must be string")
        .to_string();
    assert!(!batch_id.is_empty());

    let (agenda_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "agenda",
            "--from",
            "2026-12-25",
            "--to",
            "2026-12-26",
        ],
        &envs,
        None,
    );
    assert_eq!(agenda_out.status.code(), Some(0));
    let agenda_text = String::from_utf8(agenda_out.stdout.clone()).unwrap();
    assert!(
        agenda_text.contains("周报复盘"),
        "expected agenda to contain 周报复盘, got: {agenda_text}"
    );

    let (undo_out, _) = run_faro(&["--db", db_str, "--json", "undo", &batch_id], &envs, None);
    assert_eq!(undo_out.status.code(), Some(0));
    let undo_json = parse_json(&undo_out);
    assert_eq!(undo_json["ok"], true);
    assert_eq!(undo_json["batch_id"], batch_id);

    // Second undo on same batch_id returns exit code 2
    let (undo2_out, _) = run_faro(&["--db", db_str, "--json", "undo", &batch_id], &envs, None);
    assert_eq!(undo2_out.status.code(), Some(2));
    let undo2_json = parse_json(&undo2_out);
    assert_eq!(undo2_json["ok"], false);
    assert!(undo2_json["error"].as_str().unwrap_or("").contains("already undone"));

    let (agenda_after, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "agenda",
            "--from",
            "2026-12-25",
            "--to",
            "2026-12-26",
        ],
        &envs,
        None,
    );
    assert_eq!(agenda_after.status.code(), Some(0));
    let agenda_after_text = String::from_utf8(agenda_after.stdout).unwrap();
    assert!(
        !agenda_after_text.contains("周报复盘"),
        "expected 周报复盘 removed after undo, got: {agenda_after_text}"
    );
}

#[test]
fn strict_conflict_exits_nonzero_with_structured_conflicts_envelope() {
    let tmp = TempDir::new("conflict");
    let db_path = tmp.path().join("faro.db");
    let db_str = db_path.to_str().unwrap();

    let (add1, _) = run_faro(
        &[
            "--db",
            db_str,
            "add",
            "Morning Block",
            "--start",
            "2026-12-25 09:00",
            "--end",
            "2026-12-25 10:00",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(
        add1.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&add1.stderr)
    );
    let add1_json = parse_json(&add1);
    assert_eq!(add1_json["ok"], true);
    assert!(add1_json["batch_id"].as_str().is_some());

    // Strict conflicting add -> exit code 2, ok=false, conflicts.len() == 1
    let (add2, _) = run_faro(
        &[
            "--db",
            db_str,
            "add",
            "Overlap Block",
            "--start",
            "2026-12-25 09:30",
            "--end",
            "2026-12-25 10:30",
            "--strict",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(add2.status.code(), Some(2));
    let add2_json = parse_json(&add2);
    assert_eq!(add2_json["ok"], false);
    assert_eq!(add2_json["conflicts"].as_array().unwrap().len(), 1);
    assert_eq!(
        add2_json["conflicts"][0]["existing_title"],
        "Morning Block"
    );

    // Dry-run conflicting add -> exit code 0, ok=true, batch_id=null, conflicts.len() == 1
    let (dry, _) = run_faro(
        &[
            "--db",
            db_str,
            "add",
            "Dry Run Block",
            "--start",
            "2026-12-25 09:30",
            "--end",
            "2026-12-25 10:30",
            "--dry-run",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(dry.status.code(), Some(0));
    let dry_json = parse_json(&dry);
    assert_eq!(dry_json["ok"], true);
    assert!(dry_json["batch_id"].is_null());
    assert_eq!(dry_json["conflicts"].as_array().unwrap().len(), 1);

    // Neither rejected nor dry-run task persisted
    let (list_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "list",
            "--today",
            "--date",
            "2026-12-25",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(list_out.status.code(), Some(0));
    let list_json = parse_json(&list_out);
    let tasks = list_json["data"].as_array().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["title"], "Morning Block");
}

#[test]
fn ipc_client_forwards_exec_with_bearer_token_when_server_is_alive() {
    let tmp = TempDir::new("mock-ipc");
    let unused_db_path = tmp.path().join("should-not-exist.db");
    let ipc_path = tmp.path().join("ipc.json");
    let token = "secret-test-token-123";

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    listener.set_nonblocking(true).expect("set nonblocking");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);
    let recorded = Arc::new(Mutex::new(Vec::<(String, String, Option<String>, String)>::new()));
    let recorded_clone = Arc::clone(&recorded);

    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut handled = 0usize;
        while handled < 2 && !stop_clone.load(Ordering::Relaxed) && Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).expect("set blocking");
                    let (method, path, headers, body) = read_http_request(&mut stream);
                    let auth = headers
                        .iter()
                        .find(|(k, _)| k == "authorization")
                        .map(|(_, v)| v.clone());
                    recorded_clone
                        .lock()
                        .unwrap()
                        .push((method.clone(), path.clone(), auth.clone(), body.clone()));
                    if method == "GET" && path == "/health" {
                        write_http_json(&mut stream, "200 OK", r#"{"ok":true,"app":"faro"}"#);
                    } else if method == "POST" && path == "/v1/exec" {
                        assert_eq!(auth.as_deref(), Some("Bearer secret-test-token-123"));
                        let resp = json!({
                            "ok": true,
                            "data": { "source": "mock-ipc-hit" },
                            "conflicts": [],
                            "warnings": [],
                            "batch_id": null,
                            "error": null
                        });
                        write_http_json(&mut stream, "200 OK", &resp.to_string());
                    } else {
                        write_http_json(&mut stream, "404 Not Found", r#"{"ok":false,"error":"nope"}"#);
                    }
                    handled += 1;
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(err) => panic!("mock server accept failed: {err}"),
            }
        }
    });

    std::fs::write(
        &ipc_path,
        serde_json::to_string(&json!({
            "port": port,
            "token": token,
            "pid": std::process::id()
        }))
        .unwrap(),
    )
    .unwrap();

    let (out, _) = run_faro(
        &[
            "--db",
            unused_db_path.to_str().unwrap(),
            "agenda",
            "--from",
            "2026-12-25",
            "--to",
            "2026-12-26",
            "--json",
        ],
        &[("FARO_IPC_FILE", ipc_path.to_str().unwrap())],
        None,
    );
    stop.store(true, Ordering::Relaxed);
    handle.join().expect("mock server thread");

    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let resp = parse_json(&out);
    assert_eq!(resp["ok"], true);
    assert_eq!(resp["data"]["source"], "mock-ipc-hit");
    assert!(
        !unused_db_path.exists(),
        "direct SQLite DB should not be opened when IPC server handles request"
    );

    let reqs = recorded.lock().unwrap();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].0, "GET");
    assert_eq!(reqs[0].1, "/health");
    assert_eq!(reqs[1].0, "POST");
    assert_eq!(reqs[1].1, "/v1/exec");
    assert_eq!(reqs[1].2.as_deref(), Some("Bearer secret-test-token-123"));
    let req_body: Value = serde_json::from_str(&reqs[1].3).unwrap();
    assert_eq!(req_body["command"]["type"], "agenda");
    assert_eq!(req_body["command"]["from"], "2026-12-25");
    assert_eq!(req_body["command"]["to"], "2026-12-26");
}

#[test]
fn explicit_db_skips_default_appdata_ipc_and_covers_all_subcommands() {
    let tmp = TempDir::new("subcmds");
    let db_path = tmp.path().join("faro.db");
    let fake_appdata = tmp.path().join("appdata");
    let faro_dir = fake_appdata.join("Faro");
    std::fs::create_dir_all(&faro_dir).unwrap();

    // Start a listener on fake APPDATA ipc.json and verify it is NOT hit when --db is passed
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::fs::write(
        faro_dir.join("ipc.json"),
        serde_json::to_string(&json!({
            "port": port,
            "token": "should-not-be-used",
            "pid": std::process::id()
        }))
        .unwrap(),
    )
    .unwrap();

    let db_str = db_path.to_str().unwrap();
    let appdata_str = fake_appdata.to_str().unwrap();
    let envs = [("APPDATA", appdata_str)];

    // add with priority, tag, reminder, and repeat
    let (add_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "add",
            "Plan Sprint",
            "--start",
            "2026-12-25 10:00",
            "--end",
            "11:00",
            "--priority",
            "high",
            "--tag",
            "work",
            "--remind",
            "soft:-15m,strong:0m",
            "--repeat",
            "cn_workday",
            "--json",
        ],
        &envs,
        None,
    );
    assert_eq!(
        add_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&add_out.stderr)
    );
    let add_json = parse_json(&add_out);
    assert_eq!(add_json["ok"], true);
    let task_id = add_json["data"]["id"].as_str().unwrap().to_string();

    // show
    let (show_out, _) = run_faro(&["--db", db_str, "show", &task_id, "--json"], &envs, None);
    assert_eq!(show_out.status.code(), Some(0));
    let show_json = parse_json(&show_out);
    assert_eq!(show_json["data"]["title"], "Plan Sprint");
    assert_eq!(show_json["data"]["priority"], "high");
    assert_eq!(show_json["data"]["tags"], json!(["work"]));
    assert_eq!(show_json["data"]["reminders"].as_array().unwrap().len(), 2);

    // free-slots
    let (slots_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "free-slots",
            "--from",
            "2026-12-25",
            "--to",
            "2026-12-25",
            "--work-hours",
            "09:00-12:00",
            "--min-minutes",
            "30",
            "--json",
        ],
        &envs,
        None,
    );
    assert_eq!(slots_out.status.code(), Some(0));
    let slots = parse_json(&slots_out)["data"].as_array().unwrap().clone();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["duration_minutes"], 60);
    assert_eq!(slots[1]["duration_minutes"], 60);

    // habits status
    let (habits_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "habits",
            "status",
            "--date",
            "2026-12-25",
            "--json",
        ],
        &envs,
        None,
    );
    assert_eq!(habits_out.status.code(), Some(0));
    assert_eq!(parse_json(&habits_out)["ok"], true);

    // focus stats
    let (focus_out, _) = run_faro(
        &["--db", db_str, "focus", "stats", "--range", "7d", "--json"],
        &envs,
        None,
    );
    assert_eq!(focus_out.status.code(), Some(0));
    assert_eq!(parse_json(&focus_out)["data"]["session_count"], 0);

    // update + reschedule + done + delete + batch --file + history
    let (upd_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "update",
            &task_id,
            "--title",
            "Sprint Planning",
            "--clear-repeat",
            "--json",
        ],
        &envs,
        None,
    );
    assert_eq!(upd_out.status.code(), Some(0));
    assert_eq!(parse_json(&upd_out)["data"]["task"]["title"], "Sprint Planning");

    let (resched_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "reschedule",
            &task_id,
            "--start",
            "2026-12-26 14:00",
            "--json",
        ],
        &envs,
        None,
    );
    assert_eq!(resched_out.status.code(), Some(0));
    assert_eq!(
        parse_json(&resched_out)["data"]["task"]["start_date"],
        "2026-12-26"
    );

    let (done_out, _) = run_faro(&["--db", db_str, "done", &task_id, "--json"], &envs, None);
    assert_eq!(done_out.status.code(), Some(0));
    assert_eq!(parse_json(&done_out)["data"]["task"]["status"], "done");

    let (del_out, _) = run_faro(&["--db", db_str, "delete", &task_id, "--json"], &envs, None);
    assert_eq!(del_out.status.code(), Some(0));
    assert_eq!(parse_json(&del_out)["data"]["deleted"], true);

    let batch_file = tmp.path().join("plan.json");
    std::fs::write(
        &batch_file,
        serde_json::to_vec(&json!({
            "summary": "File batch plan",
            "ops": [
                { "op": "add", "title": "File Task", "start_date": "2026-12-27" }
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let (bf_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "batch",
            "--file",
            batch_file.to_str().unwrap(),
            "--json",
        ],
        &envs,
        None,
    );
    assert_eq!(bf_out.status.code(), Some(0));
    assert_eq!(parse_json(&bf_out)["ok"], true);

    let (hist_out, _) = run_faro(
        &["--db", db_str, "history", "--limit", "10", "--json"],
        &envs,
        None,
    );
    assert_eq!(hist_out.status.code(), Some(0));
    let hist = parse_json(&hist_out)["data"].as_array().unwrap().clone();
    assert!(hist.len() >= 6);
    assert_eq!(hist[0]["summary"], "File batch plan");

    // Non-JSON smoke test
    let (human_out, _) = run_faro(
        &["--db", db_str, "agenda", "--from", "2026-12-27", "--to", "2026-12-27"],
        &envs,
        None,
    );
    assert_eq!(human_out.status.code(), Some(0));
    let human_text = String::from_utf8(human_out.stdout).unwrap();
    assert!(human_text.contains("File Task"));

    // Confirm fake APPDATA IPC server was never contacted
    assert!(
        matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
        "default APPDATA ipc.json must not be contacted when --db is explicitly set"
    );
}

#[test]
fn batch_update_null_clears_and_datetime_strings_and_list_date_behavior() {
    let tmp = TempDir::new("batch-update-list-date");
    let db_path = tmp.path().join("faro.db");
    let db_str = db_path.to_str().unwrap();

    // Seed one task on 2026-12-25 (with notes & recurrence) and one on 2026-12-28.
    let (add_dec25, _) = run_faro(
        &[
            "--db",
            db_str,
            "add",
            "Dec25 Task",
            "--notes",
            "keep me",
            "--start",
            "2026-12-25 09:00",
            "--end",
            "10:00",
            "--repeat",
            "daily",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(add_dec25.status.code(), Some(0));
    let task_id = parse_json(&add_dec25)["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (add_dec28, _) = run_faro(
        &[
            "--db",
            db_str,
            "add",
            "Dec28 Task",
            "--start",
            "2026-12-28 09:00",
            "--end",
            "10:00",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(add_dec28.status.code(), Some(0));

    // `faro list --date <DATE>` without `--today`/`--next7` filters as today view for that date.
    let (list_date, _) = run_faro(
        &["--db", db_str, "list", "--date", "2026-12-25", "--json"],
        &[],
        None,
    );
    assert_eq!(list_date.status.code(), Some(0));
    let listed = parse_json(&list_date)["data"].as_array().unwrap().clone();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], task_id);

    // Incompatible views reject `--date` with exit code 2.
    for view_flag in ["--inbox", "--completed", "--trash"] {
        let (bad_list, _) = run_faro(
            &[
                "--db",
                db_str,
                "list",
                view_flag,
                "--date",
                "2026-12-25",
                "--json",
            ],
            &[],
            None,
        );
        assert_eq!(
            bad_list.status.code(),
            Some(2),
            "expected exit 2 for {view_flag} --date"
        );
        assert_eq!(parse_json(&bad_list)["ok"], false);
    }

    // Batch update accepts RFC3339 & local datetime strings, clears recurrence via explicit null,
    // and preserves omitted fields like notes_md.
    let update_payload = serde_json::to_vec(&json!([
        {
            "op": "update",
            "id": task_id,
            "patch": {
                "start_at": "2026-12-25T15:00:00+08:00",
                "end_at": "2026-12-25 16:30",
                "recurrence_rule_json": null
            }
        }
    ]))
    .unwrap();
    let (upd_out, _) = run_faro(
        &["--db", db_str, "--tz", "Asia/Shanghai", "batch", "--stdin", "--json"],
        &[],
        Some(&update_payload),
    );
    assert_eq!(
        upd_out.status.code(),
        Some(0),
        "stderr: {}, stdout: {}",
        String::from_utf8_lossy(&upd_out.stderr),
        String::from_utf8_lossy(&upd_out.stdout)
    );
    assert_eq!(parse_json(&upd_out)["ok"], true);

    let (show_after, _) = run_faro(&["--db", db_str, "show", &task_id, "--json"], &[], None);
    assert_eq!(show_after.status.code(), Some(0));
    let task_after = parse_json(&show_after)["data"].clone();
    let expected_start = chrono::DateTime::parse_from_rfc3339("2026-12-25T15:00:00+08:00")
        .unwrap()
        .timestamp_millis();
    let expected_end = chrono::DateTime::parse_from_rfc3339("2026-12-25T16:30:00+08:00")
        .unwrap()
        .timestamp_millis();
    assert_eq!(task_after["start_at"], expected_start);
    assert_eq!(task_after["end_at"], expected_end);
    assert!(
        task_after["recurrence_rule_json"].is_null(),
        "expected recurrence_rule_json cleared to null, got: {}",
        task_after["recurrence_rule_json"]
    );
    assert_eq!(task_after["notes_md"], "keep me");

    // Explicit null clears start_at / end_at / start_date as well.
    let clear_payload = serde_json::to_vec(&json!([
        {
            "op": "update",
            "id": task_id,
            "patch": {
                "start_at": null,
                "end_at": null,
                "start_date": null
            }
        }
    ]))
    .unwrap();
    let (clear_out, _) = run_faro(
        &["--db", db_str, "batch", "--stdin", "--json"],
        &[],
        Some(&clear_payload),
    );
    assert_eq!(clear_out.status.code(), Some(0));
    let (show_cleared, _) = run_faro(&["--db", db_str, "show", &task_id, "--json"], &[], None);
    let cleared_task = parse_json(&show_cleared)["data"].clone();
    assert!(cleared_task["start_at"].is_null());
    assert!(cleared_task["end_at"].is_null());
    assert!(cleared_task["start_date"].is_null());

    // Invalid recurrence_rule_json is rejected in both add and update batch ops.
    let bad_add = serde_json::to_vec(&json!([
        {
            "op": "add",
            "title": "Bad Repeat",
            "recurrence_rule_json": "{\"type\":\"bogus\"}"
        }
    ]))
    .unwrap();
    let (bad_add_out, _) = run_faro(
        &["--db", db_str, "batch", "--stdin", "--json"],
        &[],
        Some(&bad_add),
    );
    assert_eq!(bad_add_out.status.code(), Some(2));
    assert_eq!(parse_json(&bad_add_out)["ok"], false);

    let bad_upd = serde_json::to_vec(&json!([
        {
            "op": "update",
            "id": task_id,
            "patch": {
                "recurrence_rule_json": "not-json"
            }
        }
    ]))
    .unwrap();
    let (bad_upd_out, _) = run_faro(
        &["--db", db_str, "batch", "--stdin", "--json"],
        &[],
        Some(&bad_upd),
    );
    assert_eq!(bad_upd_out.status.code(), Some(2));
    assert_eq!(parse_json(&bad_upd_out)["ok"], false);
}

#[test]
fn foreign_health_server_is_ignored_without_sending_bearer_token_and_falls_back_to_sqlite() {
    let tmp = TempDir::new("foreign-health");
    let db_path = tmp.path().join("fallback.db");
    let ipc_path = tmp.path().join("ipc.json");
    let token = "never-leak-this-token";

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind foreign server");
    listener.set_nonblocking(true).expect("set nonblocking");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);
    let recorded = Arc::new(Mutex::new(Vec::<(String, String, Option<String>)>::new()));
    let recorded_clone = Arc::clone(&recorded);

    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !stop_clone.load(Ordering::Relaxed) && Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).expect("set blocking");
                    let (method, path, headers, _) = read_http_request(&mut stream);
                    let auth = headers
                        .iter()
                        .find(|(k, _)| k == "authorization")
                        .map(|(_, v)| v.clone());
                    recorded_clone
                        .lock()
                        .unwrap()
                        .push((method.clone(), path.clone(), auth));
                    write_http_json(&mut stream, "200 OK", r#"{"status":"other"}"#);
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(err) => panic!("foreign server accept failed: {err}"),
            }
        }
    });

    std::fs::write(
        &ipc_path,
        serde_json::to_string(&json!({
            "port": port,
            "token": token,
            "pid": std::process::id()
        }))
        .unwrap(),
    )
    .unwrap();

    let (out, _) = run_faro(
        &[
            "--db",
            db_path.to_str().unwrap(),
            "add",
            "Fallback Task",
            "--start",
            "2026-12-25",
            "--json",
        ],
        &[("FARO_IPC_FILE", ipc_path.to_str().unwrap())],
        None,
    );
    stop.store(true, Ordering::Relaxed);
    handle.join().expect("foreign server thread");

    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let resp = parse_json(&out);
    assert_eq!(resp["ok"], true);
    assert_eq!(resp["data"]["task"]["title"], "Fallback Task");
    assert!(db_path.exists(), "expected fallback to local SQLite DB");

    let reqs = recorded.lock().unwrap();
    assert_eq!(reqs.len(), 1, "only GET /health should be contacted: {reqs:?}");
    assert_eq!(reqs[0].0, "GET");
    assert_eq!(reqs[0].1, "/health");
    assert!(reqs[0].2.is_none(), "Bearer token must never be sent to foreign server");
}

#[test]
fn batch_stdin_strips_utf8_bom_prefix() {
    let tmp = TempDir::new("bom-batch");
    let db_path = tmp.path().join("faro.db");
    let db_str = db_path.to_str().unwrap();

    let mut payload = b"\xef\xbb\xbf".to_vec();
    payload.extend_from_slice(
        serde_json::to_vec(&json!([
            { "op": "add", "title": "BOM Task", "start_date": "2026-12-25" }
        ]))
        .unwrap()
        .as_slice(),
    );

    let (out, _) = run_faro(
        &["--db", db_str, "--json", "batch", "--stdin"],
        &[],
        Some(&payload),
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}, stdout: {}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    let resp = parse_json(&out);
    assert_eq!(resp["ok"], true);
    assert_eq!(resp["data"]["op_count"], 1);
}

#[test]
fn tags_command_lists_active_counts_in_json_and_human_modes() {
    let tmp = TempDir::new("tags");
    let db_path = tmp.path().join("faro.db");
    let db_str = db_path.to_str().unwrap();

    let (a1, _) = run_faro(
        &["--db", db_str, "add", "Task A", "--tag", "工作", "--tag", "beta", "--json"],
        &[],
        None,
    );
    assert_eq!(a1.status.code(), Some(0));
    let (a2, _) = run_faro(
        &["--db", db_str, "add", "Task B", "--tag", "工作", "--tag", "Alpha", "--json"],
        &[],
        None,
    );
    assert_eq!(a2.status.code(), Some(0));
    let (a3, _) = run_faro(
        &["--db", db_str, "add", "Task Done", "--tag", "工作", "--tag", "doneonly", "--json"],
        &[],
        None,
    );
    let done_id = parse_json(&a3)["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(
        run_faro(&["--db", db_str, "done", &done_id, "--json"], &[], None)
            .0
            .status
            .code(),
        Some(0)
    );

    let (tags_json_out, _) = run_faro(&["--db", db_str, "tags", "--json"], &[], None);
    assert_eq!(
        tags_json_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&tags_json_out.stderr)
    );
    let env = parse_json(&tags_json_out);
    assert_eq!(env["ok"], true);
    let tags = env["data"].as_array().unwrap();
    assert_eq!(tags.len(), 3);
    assert_eq!(tags[0]["name"], "工作");
    assert_eq!(tags[0]["task_count"], 2);
    assert_eq!(tags[1]["name"], "Alpha");
    assert_eq!(tags[1]["task_count"], 1);
    assert_eq!(tags[2]["name"], "beta");
    assert_eq!(tags[2]["task_count"], 1);

    let (tags_human_out, _) = run_faro(&["--db", db_str, "tags"], &[], None);
    assert_eq!(tags_human_out.status.code(), Some(0));
    let text = String::from_utf8(tags_human_out.stdout).unwrap();
    assert_eq!(text, "#工作 (2)\n#Alpha (1)\n#beta (1)\n");
}

#[test]
fn backup_export_restore_and_ticktick_ics_import_work_end_to_end() {
    let tmp = TempDir::new("io-e2e");
    let src_db = tmp.path().join("src.db");
    let dst_db = tmp.path().join("dst.db");
    let backup_file = tmp.path().join("nested/backup.json");
    let csv_file = tmp.path().join("ticktick.csv");
    let ics_file = tmp.path().join("cal.ics");

    let src_str = src_db.to_str().unwrap();
    let dst_str = dst_db.to_str().unwrap();
    let backup_str = backup_file.to_str().unwrap();
    let csv_str = csv_file.to_str().unwrap();
    let ics_str = ics_file.to_str().unwrap();

    // 1. Seed source DB with a TickTick CSV import (BOM + preamble + out-of-order parentId).
    let raw_csv = concat!(
        "\u{feff}\"Date: 2026-12-25+0800\"\r\n",
        "\"Version: 7.1\"\r\n",
        "\r\n",
        "\"List Name\",\"Title\",\"Tags\",\"Priority\",\"Status\",\"Start Date\",\"Timezone\",\"Is All Day\",\"taskId\",\"parentId\"\r\n",
        "\"Work\",\"Child Item\",\"sub\",\"3\",\"0\",\"2026-12-25\",\"Asia/Shanghai\",\"true\",\"c1\",\"p1\"\r\n",
        "\"Work\",\"Parent Item\",\"plan\",\"5\",\"0\",\"2026-12-25\",\"Asia/Shanghai\",\"true\",\"p1\",\"\"\r\n"
    );
    std::fs::write(&csv_file, raw_csv.as_bytes()).unwrap();

    // Dry-run does not mutate DB.
    let (dry_csv, _) = run_faro(
        &["--db", src_str, "import", "ticktick", "--file", csv_str, "--dry-run", "--json"],
        &[],
        None,
    );
    assert_eq!(dry_csv.status.code(), Some(0));
    let dry_json = parse_json(&dry_csv);
    assert_eq!(dry_json["data"]["format"], "ticktick_csv");
    assert_eq!(dry_json["data"]["total_items"], 2);
    assert_eq!(dry_json["data"]["subtask_count"], 1);
    let (empty_list, _) = run_faro(&["--db", src_str, "list", "--json"], &[], None);
    assert_eq!(parse_json(&empty_list)["data"].as_array().unwrap().len(), 0);

    // Real import creates list + parent + linked child.
    let (imp_csv, _) = run_faro(
        &["--db", src_str, "import", "ticktick", "--file", csv_str, "--json"],
        &[],
        None,
    );
    assert_eq!(
        imp_csv.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&imp_csv.stderr)
    );
    let imp_json = parse_json(&imp_csv);
    assert_eq!(imp_json["data"]["imported_lists"], 1);
    assert_eq!(imp_json["data"]["imported_tasks"], 2);
    assert_eq!(imp_json["data"]["imported_subtasks"], 1);

    // Second import skips duplicates; --allow-duplicates imports again.
    let (dup_csv, _) = run_faro(
        &["--db", src_str, "import", "ticktick", "--file", csv_str, "--json"],
        &[],
        None,
    );
    assert_eq!(parse_json(&dup_csv)["data"]["skipped_duplicates"], 2);
    let (allow_csv, _) = run_faro(
        &[
            "--db",
            src_str,
            "import",
            "ticktick",
            "--file",
            csv_str,
            "--allow-duplicates",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(parse_json(&allow_csv)["data"]["imported_tasks"], 2);

    // 2. Import .ics into the "Work" list.
    let raw_ics = concat!(
        "BEGIN:VCALENDAR\r\n",
        "VERSION:2.0\r\n",
        "BEGIN:VEVENT\r\n",
        "SUMMARY:Team Sync\r\n",
        "DTSTART;TZID=Asia/Shanghai:20261226T090000\r\n",
        "DTEND;TZID=Asia/Shanghai:20261226T100000\r\n",
        "END:VEVENT\r\n",
        "END:VCALENDAR\r\n"
    );
    std::fs::write(&ics_file, raw_ics.as_bytes()).unwrap();
    let (dry_ics, _) = run_faro(
        &[
            "--db", src_str, "import", "ics", "--file", ics_str, "--list", "Work", "--dry-run",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(dry_ics.status.code(), Some(0));
    assert_eq!(parse_json(&dry_ics)["data"]["total_items"], 1);

    let (imp_ics, _) = run_faro(
        &["--db", src_str, "import", "ics", "--file", ics_str, "--list", "Work", "--json"],
        &[],
        None,
    );
    assert_eq!(imp_ics.status.code(), Some(0));
    assert_eq!(parse_json(&imp_ics)["data"]["imported_tasks"], 1);

    // 3. Export full backup JSON to --out file and restore into fresh DB in replace mode.
    let (exp_out, _) = run_faro(
        &["--db", src_str, "backup", "export", "--out", backup_str, "--json"],
        &[],
        None,
    );
    assert_eq!(
        exp_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&exp_out.stderr)
    );
    assert!(backup_file.exists());

    // Seed dst with a task that replace mode removes.
    let (seed_dst, _) = run_faro(&["--db", dst_str, "add", "Stale", "--json"], &[], None);
    assert_eq!(seed_dst.status.code(), Some(0));

    let (restore_out, _) = run_faro(
        &[
            "--db",
            dst_str,
            "backup",
            "restore",
            "--file",
            backup_str,
            "--mode",
            "replace",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(
        restore_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&restore_out.stderr)
    );
    let restore_json = parse_json(&restore_out);
    assert_eq!(restore_json["data"]["lists"], 1);
    assert_eq!(restore_json["data"]["tasks"], 5);

    let (dst_list, _) = run_faro(&["--db", dst_str, "list", "--json"], &[], None);
    let dst_tasks = parse_json(&dst_list)["data"].as_array().unwrap().clone();
    assert_eq!(dst_tasks.len(), 5);
    assert!(dst_tasks.iter().all(|t| t["title"] != "Stale"));
    assert!(dst_tasks.iter().any(|t| t["title"] == "Team Sync"));

    // Invalid restore mode returns exit code 2.
    let (bad_mode, _) = run_faro(
        &[
            "--db",
            dst_str,
            "backup",
            "restore",
            "--file",
            backup_str,
            "--mode",
            "bogus",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(bad_mode.status.code(), Some(2));
}

#[test]
fn ipc_client_forwards_import_ticktick_so_gui_receives_mutation() {
    let tmp = TempDir::new("mock-ipc-import");
    let ipc_path = tmp.path().join("ipc.json");
    let csv_file = tmp.path().join("one.csv");
    std::fs::write(&csv_file, "Title\nFrom IPC\n").unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);
    let seen_cmd_type = Arc::new(Mutex::new(None::<String>));
    let seen_clone = Arc::clone(&seen_cmd_type);

    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut handled = 0usize;
        while handled < 2 && !stop_clone.load(Ordering::Relaxed) && Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    let (method, path, _headers, body) = read_http_request(&mut stream);
                    if method == "GET" && path == "/health" {
                        write_http_json(&mut stream, "200 OK", r#"{"ok":true,"app":"faro"}"#);
                    } else if method == "POST" && path == "/v1/exec" {
                        let parsed: Value = serde_json::from_str(&body).unwrap();
                        *seen_clone.lock().unwrap() =
                            parsed["command"]["type"].as_str().map(str::to_string);
                        write_http_json(
                            &mut stream,
                            "200 OK",
                            &json!({
                                "ok": true,
                                "data": {
                                    "imported_lists": 0,
                                    "imported_tasks": 1,
                                    "imported_subtasks": 0,
                                    "skipped_duplicates": 0,
                                    "warnings": []
                                },
                                "conflicts": [],
                                "warnings": [],
                                "batch_id": null,
                                "error": null
                            })
                            .to_string(),
                        );
                    }
                    handled += 1;
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(err) => panic!("accept failed: {err}"),
            }
        }
    });

    std::fs::write(
        &ipc_path,
        serde_json::to_string(&json!({
            "port": port,
            "token": "tok-import",
            "pid": std::process::id()
        }))
        .unwrap(),
    )
    .unwrap();

    let (out, _) = run_faro(
        &[
            "import",
            "ticktick",
            "--file",
            csv_file.to_str().unwrap(),
            "--json",
        ],
        &[("FARO_IPC_FILE", ipc_path.to_str().unwrap())],
        None,
    );
    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();

    assert_eq!(out.status.code(), Some(0));
    assert_eq!(seen_cmd_type.lock().unwrap().as_deref(), Some("import_ticktick"));
}

#[derive(Default)]
struct MockWebDavState {
    dirs: std::collections::HashSet<String>,
    files: std::collections::HashMap<String, (Vec<u8>, String)>,
    etag_seq: u64,
}

fn spawn_mock_webdav_server(
    expected_auth: &'static str,
) -> (u16, Arc<AtomicBool>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock webdav");
    listener.set_nonblocking(true).expect("set nonblocking");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);
    let state = Arc::new(Mutex::new(MockWebDavState::default()));

    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !stop_clone.load(Ordering::Relaxed) && Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).expect("set blocking");
                    handle_mock_webdav_conn(&mut stream, &state, expected_auth);
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(err) => panic!("mock webdav accept failed: {err}"),
            }
        }
    });
    (port, stop, handle)
}

fn handle_mock_webdav_conn(
    stream: &mut TcpStream,
    state: &Arc<Mutex<MockWebDavState>>,
    expected_auth: &str,
) {
    let (method, raw_path, headers, body) = read_http_request(stream);
    let auth = headers
        .iter()
        .find(|(k, _)| k == "authorization")
        .map(|(_, v)| v.as_str());
    if auth != Some(expected_auth) {
        let resp = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    let path = raw_path
        .split(['?', '#'])
        .next()
        .unwrap_or("/")
        .trim_end_matches('/');
    let norm_path = if path.is_empty() {
        "/".to_string()
    } else {
        path.to_string()
    };

    match method.as_str() {
        "MKCOL" => {
            state.lock().unwrap().dirs.insert(norm_path);
            let resp = "HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(resp.as_bytes());
        }
        "PUT" => {
            let if_match = headers
                .iter()
                .find(|(k, _)| k == "if-match")
                .map(|(_, v)| v.as_str());
            let mut st = state.lock().unwrap();
            if let Some(expected_etag) = if_match {
                let current_etag = st.files.get(&norm_path).map(|(_, e)| e.as_str());
                if current_etag != Some(expected_etag) {
                    let resp = "HTTP/1.1 412 Precondition Failed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(resp.as_bytes());
                    return;
                }
            }
            st.etag_seq += 1;
            let etag = format!("\"etag-{}\"", st.etag_seq);
            st.files.insert(norm_path, (body.into_bytes(), etag.clone()));
            let resp = format!(
                "HTTP/1.1 201 Created\r\nETag: {etag}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(resp.as_bytes());
        }
        "GET" => {
            let st = state.lock().unwrap();
            if let Some((data, etag)) = st.files.get(&norm_path) {
                let header = format!(
                    "HTTP/1.1 200 OK\r\nETag: {etag}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(data);
            } else {
                let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes());
            }
        }
        "PROPFIND" => {
            let st = state.lock().unwrap();
            let prefix = if norm_path == "/" {
                "/".to_string()
            } else {
                format!("{norm_path}/")
            };
            let mut xml = String::from(
                r#"<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:">"#,
            );
            let self_href = if norm_path == "/" {
                "/".to_string()
            } else {
                format!("{norm_path}/")
            };
            xml.push_str(&format!(
                "<d:response><d:href>{self_href}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
            ));
            let mut seen_dirs = std::collections::BTreeSet::new();
            for d in &st.dirs {
                if let Some(rest) = d.strip_prefix(&prefix) {
                    if !rest.is_empty() && !rest.contains('/') {
                        seen_dirs.insert(rest.to_string());
                    }
                }
            }
            for child_dir in seen_dirs {
                xml.push_str(&format!(
                    "<d:response><d:href>{prefix}{child_dir}/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
                ));
            }
            for (f, (_, etag)) in &st.files {
                if let Some(rest) = f.strip_prefix(&prefix) {
                    if !rest.is_empty() && !rest.contains('/') {
                        xml.push_str(&format!(
                            "<d:response><d:href>{prefix}{rest}</d:href><d:propstat><d:prop><d:resourcetype/><d:getetag>{etag}</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
                        ));
                    }
                }
            }
            xml.push_str("</d:multistatus>");
            let resp = format!(
                "HTTP/1.1 207 Multi-Status\r\nContent-Type: application/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{xml}",
                xml.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
        "DELETE" => {
            state.lock().unwrap().files.remove(&norm_path);
            let resp = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(resp.as_bytes());
        }
        _ => {
            let resp = "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(resp.as_bytes());
        }
    }
    let _ = stream.flush();
}

#[test]
fn cli_sync_status_and_recovery_code_roundtrip() {
    let tmp = TempDir::new("sync-status-rc");
    let db_a = tmp.path().join("a.db");
    let db_b = tmp.path().join("b.db");
    let db_a_str = db_a.to_str().unwrap();
    let db_b_str = db_b.to_str().unwrap();

    // 1. status initializes local vault key without exposing raw key/recovery code
    let (status_out, _) = run_faro(&["--db", db_a_str, "sync", "status", "--json"], &[], None);
    assert_eq!(
        status_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&status_out.stderr)
    );
    let status_stdout = String::from_utf8(status_out.stdout.clone()).unwrap();
    let status_json = parse_json(&status_out);
    assert_eq!(status_json["ok"], true);
    let fp_a = status_json["data"]["vault_fingerprint"]
        .as_str()
        .expect("vault_fingerprint must be string")
        .to_string();
    assert_eq!(fp_a.len(), 14);
    assert!(!status_stdout.contains("FARO1-"));
    assert_eq!(status_json["data"]["lan_client"]["paired"], false);
    assert_eq!(status_json["data"]["paired_devices_count"], 0);

    // 2. recovery-code without --show returns fingerprint + hint, never the code
    let (hint_out, _) = run_faro(
        &["--db", db_a_str, "sync", "recovery-code", "--json"],
        &[],
        None,
    );
    assert_eq!(hint_out.status.code(), Some(0));
    let hint_stdout = String::from_utf8(hint_out.stdout.clone()).unwrap();
    let hint_json = parse_json(&hint_out);
    assert_eq!(hint_json["data"]["vault_fingerprint"], fp_a);
    assert_eq!(hint_json["data"]["revealed"], false);
    assert!(!hint_stdout.contains("FARO1-"));

    // 3. recovery-code --show reveals FARO1-... code
    let (show_out, _) = run_faro(
        &["--db", db_a_str, "sync", "recovery-code", "--show", "--json"],
        &[],
        None,
    );
    assert_eq!(show_out.status.code(), Some(0));
    let show_json = parse_json(&show_out);
    let recovery_code = show_json["data"]["recovery_code"]
        .as_str()
        .expect("recovery_code must be string")
        .to_string();
    assert!(recovery_code.starts_with("FARO1-"));

    // Confirm raw key/recovery code never appears in sync status
    let key_b64 = faro_core::VaultCrypto::ensure_vault_key(&faro_core::FaroDb::open(&db_a).unwrap())
        .unwrap()
        .to_base64();
    assert!(!status_stdout.contains(&recovery_code));
    assert!(!status_stdout.contains(&key_b64));

    // 4. Import recovery code into DB_B -> matching fingerprint
    let (imp_out, _) = run_faro(
        &[
            "--db",
            db_b_str,
            "sync",
            "recovery-code",
            "--import",
            &recovery_code,
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(
        imp_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&imp_out.stderr)
    );
    let imp_json = parse_json(&imp_out);
    assert_eq!(imp_json["ok"], true);
    assert_eq!(imp_json["data"]["vault_fingerprint"], fp_a);

    // 5. Invalid recovery code exits 2 with ok=false
    let (bad_out, _) = run_faro(
        &[
            "--db",
            db_b_str,
            "sync",
            "recovery-code",
            "--import",
            "FARO1-INVALID",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(bad_out.status.code(), Some(2));
    assert_eq!(parse_json(&bad_out)["ok"], false);

    // 6. sync now with no target configured exits 2
    let (now_out, _) = run_faro(&["--db", db_a_str, "sync", "now", "--json"], &[], None);
    assert_eq!(now_out.status.code(), Some(2));
    assert_eq!(parse_json(&now_out)["ok"], false);

    // 7. No sync_ops emitted by status/export/import
    for path in [&db_a, &db_b] {
        let db = faro_core::FaroDb::open(path).unwrap();
        let op_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(op_count, 0);
    }

    // 8. lan discover smoke check with mDNS disabled
    let (disc_out, _) = run_faro(
        &["--db", db_a_str, "sync", "lan", "discover", "--timeout-ms", "50", "--json"],
        &[("FARO_DISABLE_MDNS", "1")],
        None,
    );
    assert_eq!(disc_out.status.code(), Some(0));
    assert_eq!(parse_json(&disc_out)["data"], json!([]));
}

#[test]
fn cli_sync_lan_pair_sync_and_revoke_end_to_end() {
    let tmp = TempDir::new("sync-lan-e2e");
    let db_a_path = tmp.path().join("host.db");
    let db_b_path = tmp.path().join("client.db");
    let db_a_str = db_a_path.to_str().unwrap();
    let db_b_str = db_b_path.to_str().unwrap();

    let host_db = Arc::new(faro_core::FaroDb::open(&db_a_path).unwrap());
    let mut server = faro_core::LanSyncServer::start(
        Arc::clone(&host_db),
        faro_core::LanSyncServerConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            host_name: "Host PC".to_string(),
            enable_mdns: false,
        },
        Arc::new(|| {}),
    )
    .expect("start lan sync server");
    let port = server.port();
    let pairing = server.start_pairing().expect("start pairing");
    let host_addr = format!("127.0.0.1:{port}");

    // Seed a task on host DB_A
    faro_core::TaskRepo::create(
        &host_db,
        faro_core::CreateTaskInput {
            title: "From Host A".to_string(),
            ..Default::default()
        },
    )
    .expect("create host task");

    // Pair DB_B via CLI
    let (pair_out, _) = run_faro(
        &[
            "--db",
            db_b_str,
            "sync",
            "lan",
            "pair",
            "--host",
            &host_addr,
            "--code",
            &pairing.code_6,
            "--name",
            "CLI Client",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(
        pair_out.status.code(),
        Some(0),
        "stderr: {}, stdout: {}",
        String::from_utf8_lossy(&pair_out.stderr),
        String::from_utf8_lossy(&pair_out.stdout)
    );
    let pair_json = parse_json(&pair_out);
    assert_eq!(pair_json["ok"], true);
    assert!(pair_json["data"].get("device_token").is_none());

    // Verify status on DB_B never leaks device_token
    let saved_token = faro_core::LanClientConfigRepo::load(&faro_core::FaroDb::open(&db_b_path).unwrap())
        .unwrap()
        .unwrap()
        .device_token;
    let (st_b, _) = run_faro(&["--db", db_b_str, "sync", "status", "--json"], &[], None);
    assert_eq!(st_b.status.code(), Some(0));
    let st_b_stdout = String::from_utf8(st_b.stdout.clone()).unwrap();
    assert!(!st_b_stdout.contains(&saved_token));
    assert_eq!(parse_json(&st_b)["data"]["lan_client"]["paired"], true);

    // Add a task on DB_B via CLI
    let (add_b, _) = run_faro(
        &["--db", db_b_str, "add", "From Client B", "--json"],
        &[],
        None,
    );
    assert_eq!(add_b.status.code(), Some(0));

    // Sync DB_B <-> DB_A
    let (sync_out, _) = run_faro(&["--db", db_b_str, "sync", "lan", "sync", "--json"], &[], None);
    assert_eq!(
        sync_out.status.code(),
        Some(0),
        "stderr: {}, stdout: {}",
        String::from_utf8_lossy(&sync_out.stderr),
        String::from_utf8_lossy(&sync_out.stdout)
    );
    let sync_json = parse_json(&sync_out);
    assert_eq!(sync_json["ok"], true);
    assert!(sync_json["data"]["applied_ops"].as_u64().unwrap() >= 1);
    assert!(sync_json["data"]["pushed_ops"].as_u64().unwrap() >= 1);

    // Verify bidirectional convergence
    let (list_b, _) = run_faro(&["--db", db_b_str, "list", "--json"], &[], None);
    let tasks_b = parse_json(&list_b)["data"].as_array().unwrap().clone();
    assert!(tasks_b.iter().any(|t| t["title"] == "From Host A"));
    assert!(tasks_b.iter().any(|t| t["title"] == "From Client B"));

    let host_tasks = faro_core::TaskRepo::list(&host_db, faro_core::TaskFilter::default()).unwrap();
    assert!(host_tasks.iter().any(|t| t.title == "From Host A"));
    assert!(host_tasks.iter().any(|t| t.title == "From Client B"));

    // List devices on DB_A and revoke CLI Client
    let (dev_out, _) = run_faro(&["--db", db_a_str, "sync", "devices", "--json"], &[], None);
    assert_eq!(dev_out.status.code(), Some(0));
    let devices = parse_json(&dev_out)["data"].as_array().unwrap().clone();
    let cli_dev = devices
        .iter()
        .find(|d| d["device_name"] == "CLI Client")
        .expect("CLI Client must be listed");
    let client_device_id = cli_dev["device_id"].as_str().unwrap().to_string();

    let (rev_out, _) = run_faro(
        &[
            "--db",
            db_a_str,
            "sync",
            "devices",
            "--revoke",
            &client_device_id,
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(rev_out.status.code(), Some(0));
    let rev_json = parse_json(&rev_out);
    assert_eq!(rev_json["data"]["revoked"], true);

    // Subsequent sync from revoked DB_B must fail
    let (sync_revoked, _) = run_faro(
        &["--db", db_b_str, "sync", "lan", "sync", "--json"],
        &[],
        None,
    );
    assert_eq!(sync_revoked.status.code(), Some(2));
    assert_eq!(parse_json(&sync_revoked)["ok"], false);

    // --all still shows revoked device while default hides it
    let (dev_active, _) = run_faro(&["--db", db_a_str, "sync", "devices", "--json"], &[], None);
    assert!(parse_json(&dev_active)["data"].as_array().unwrap().is_empty());
    let (dev_all, _) = run_faro(
        &["--db", db_a_str, "sync", "devices", "--all", "--json"],
        &[],
        None,
    );
    assert_eq!(parse_json(&dev_all)["data"].as_array().unwrap().len(), 1);

    server.shutdown();
}

#[test]
fn cli_sync_webdav_config_and_sync_now() {
    let tmp = TempDir::new("sync-webdav-e2e");
    let db_a = tmp.path().join("a.db");
    let db_a_str = db_a.to_str().unwrap();

    // Basic base64("demo:secret-pass")
    let (port, stop, handle) = spawn_mock_webdav_server("Basic ZGVtbzpzZWNyZXQtcGFzcw==");
    let url = format!("http://127.0.0.1:{port}/dav");

    let (cfg_out, _) = run_faro(
        &[
            "--db",
            db_a_str,
            "sync",
            "webdav",
            "config",
            "--enable",
            "--url",
            &url,
            "--username",
            "demo",
            "--password",
            "secret-pass",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(
        cfg_out.status.code(),
        Some(0),
        "stderr: {}, stdout: {}",
        String::from_utf8_lossy(&cfg_out.stderr),
        String::from_utf8_lossy(&cfg_out.stdout)
    );
    let cfg_stdout = String::from_utf8(cfg_out.stdout.clone()).unwrap();
    let cfg_json = parse_json(&cfg_out);
    assert_eq!(cfg_json["ok"], true);
    assert_eq!(cfg_json["data"]["enabled"], true);
    assert_eq!(cfg_json["data"]["has_password"], true);
    assert!(!cfg_stdout.contains("secret-pass"));

    // Partial update preserves existing password
    let (upd_out, _) = run_faro(
        &[
            "--db",
            db_a_str,
            "sync",
            "webdav",
            "config",
            "--interval",
            "120",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(upd_out.status.code(), Some(0));
    let upd_json = parse_json(&upd_out);
    assert_eq!(upd_json["data"]["has_password"], true);
    assert_eq!(upd_json["data"]["auto_sync_interval_sec"], 120);

    // Test connection
    let (test_out, _) = run_faro(
        &["--db", db_a_str, "sync", "webdav", "test", "--json"],
        &[],
        None,
    );
    assert_eq!(
        test_out.status.code(),
        Some(0),
        "stderr: {}, stdout: {}",
        String::from_utf8_lossy(&test_out.stderr),
        String::from_utf8_lossy(&test_out.stdout)
    );
    assert_eq!(parse_json(&test_out)["ok"], true);

    // Add task and run `faro sync now --json`
    let (add_out, _) = run_faro(
        &["--db", db_a_str, "add", "WebDAV Task", "--json"],
        &[],
        None,
    );
    assert_eq!(add_out.status.code(), Some(0));

    let (now_out, _) = run_faro(&["--db", db_a_str, "sync", "now", "--json"], &[], None);
    assert_eq!(
        now_out.status.code(),
        Some(0),
        "stderr: {}, stdout: {}",
        String::from_utf8_lossy(&now_out.stderr),
        String::from_utf8_lossy(&now_out.stdout)
    );
    let now_json = parse_json(&now_out);
    assert_eq!(now_json["ok"], true);
    assert!(now_json["data"]["webdav"]["uploaded_ops"].as_u64().unwrap() >= 1);

    // Check status masks password and reports last_sync_at
    let (st_out, _) = run_faro(&["--db", db_a_str, "sync", "status", "--json"], &[], None);
    assert_eq!(st_out.status.code(), Some(0));
    let st_stdout = String::from_utf8(st_out.stdout.clone()).unwrap();
    let st_json = parse_json(&st_out);
    assert!(!st_stdout.contains("secret-pass"));
    assert_eq!(st_json["data"]["webdav"]["has_password"], true);
    assert!(st_json["data"]["webdav"]["last_sync_at"].as_i64().is_some());

    stop.store(true, Ordering::Relaxed);
    handle.join().expect("mock webdav thread");
}

#[test]
fn faro_mcp_stdio_roundtrip_and_m5_m6_cli_subcommands_work_end_to_end() {
    let tmp = TempDir::new("m5-m6-mcp");
    let db_path = tmp.path().join("faro.db");
    let db_str = db_path.to_str().unwrap();

    // 1. Test `faro mcp` stdio JSON-RPC 2.0 loop (notifications emit zero lines)
    let faro_bin = env!("CARGO_BIN_EXE_faro");
    let rpc_stream = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "create_task",
                "arguments": {
                    "title": "写系统重构 RFC",
                    "resistance_level": "l3",
                    "start_date": "2026-12-30",
                    "source_agent": "faro-test-agent"
                }
            }
        }),
    ]
    .iter()
    .map(|v| serde_json::to_string(v).unwrap())
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";

    let mut child = Command::new(faro_bin)
        .args(["--db", db_str, "mcp"])
        .env_remove("FARO_IPC_FILE")
        .env_remove("FARO_DB_PATH")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn faro mcp");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(rpc_stream.as_bytes())
        .unwrap();
    let mcp_out = child.wait_with_output().unwrap();
    assert_eq!(
        mcp_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&mcp_out.stderr)
    );
    let stdout_text = String::from_utf8(mcp_out.stdout).unwrap();
    let lines: Vec<&str> = stdout_text.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(
        lines.len(),
        3,
        "expected exactly 3 JSON-RPC responses (notification must be silent), got: {stdout_text}"
    );
    let r_init: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(r_init["id"], 1);
    assert_eq!(r_init["result"]["protocolVersion"], "2024-11-05");

    let r_list: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(r_list["id"], 2);
    assert_eq!(r_list["result"]["tools"].as_array().unwrap().len(), 40);

    let r_create: Value = serde_json::from_str(lines[2]).unwrap();
    assert_eq!(r_create["id"], 3);
    assert_eq!(r_create["result"]["isError"], false);
    let task_id = r_create["result"]["structuredContent"]["task"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 2. task attach-prep & task diagnose (--action swap_2min alias)
    let (prep_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "task",
            "attach-prep",
            &task_id,
            "--step0",
            "打开空白文档写 3 行目录",
            "--draft",
            "## 方案大纲\n1. 背景",
            "--resistance",
            "l3",
        ],
        &[],
        None,
    );
    assert_eq!(prep_out.status.code(), Some(0));
    let prep_json = parse_json(&prep_out);
    assert_eq!(prep_json["ok"], true);
    assert!(prep_json["batch_id"].as_str().is_some());
    assert_eq!(
        prep_json["data"]["micro_step_0"],
        "打开空白文档写 3 行目录"
    );

    let (diag_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "task",
            "diagnose",
            &task_id,
            "--action",
            "swap_2min",
            "--detail",
            "先花2分钟列出关键疑问",
        ],
        &[],
        None,
    );
    assert_eq!(diag_out.status.code(), Some(0));
    let diag_json = parse_json(&diag_out);
    assert_eq!(diag_json["ok"], true);
    assert_eq!(diag_json["data"]["micro_step_0"], "先花2分钟列出关键疑问");
    assert_eq!(diag_json["data"]["resistance_level"], "l2");

    // 3. wish add / list / summary
    let (wish_add_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "wish",
            "add",
            "冰美式一杯",
            "--tier",
            "t1",
            "--cost",
            "20",
        ],
        &[],
        None,
    );
    assert_eq!(wish_add_out.status.code(), Some(0));
    let wish_add_json = parse_json(&wish_add_out);
    assert_eq!(wish_add_json["ok"], true);
    assert_eq!(wish_add_json["data"]["title"], "冰美式一杯");

    let (wish_list_out, _) = run_faro(&["--db", db_str, "--json", "wish", "list"], &[], None);
    assert_eq!(wish_list_out.status.code(), Some(0));
    assert_eq!(parse_json(&wish_list_out)["data"].as_array().unwrap().len(), 1);

    // 4. memory add / list
    let (mem_add_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "memory",
            "add",
            "--topic",
            "peak_focus",
            "--summary",
            "上午十点前适合 5 分钟破冰",
            "--source",
            "antigravity",
        ],
        &[],
        None,
    );
    assert_eq!(mem_add_out.status.code(), Some(0));
    let (mem_list_out, _) = run_faro(&["--db", db_str, "--json", "memory", "list"], &[], None);
    assert_eq!(mem_list_out.status.code(), Some(0));
    assert_eq!(parse_json(&mem_list_out)["data"].as_array().unwrap().len(), 1);

    // 5. dump add / list / resolve + agent brief
    let (dump_add_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "dump",
            "add",
            "1. 核对季度报表 #财务\n2. 买燕麦奶",
        ],
        &[],
        None,
    );
    assert_eq!(dump_add_out.status.code(), Some(0));
    let dump_id = parse_json(&dump_add_out)["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (brief_out, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "agent",
            "brief",
            "--date",
            "2026-12-30",
        ],
        &[],
        None,
    );
    assert_eq!(brief_out.status.code(), Some(0));
    let brief_json = parse_json(&brief_out);
    assert_eq!(brief_json["ok"], true);
    assert_eq!(brief_json["data"]["pending_dumps_count"], 1);
    assert!(
        brief_json["data"]["brief_text"]
            .as_str()
            .unwrap()
            .chars()
            .count()
            <= 200
    );

    let (resolve_out, _) = run_faro(
        &["--db", db_str, "--json", "dump", "resolve", &dump_id],
        &[],
        None,
    );
    assert_eq!(resolve_out.status.code(), Some(0));
    let resolve_json = parse_json(&resolve_out);
    assert_eq!(resolve_json["ok"], true);
    assert_eq!(resolve_json["data"]["tasks"].as_array().unwrap().len(), 2);
    assert!(resolve_json["batch_id"].as_str().is_some());

    let (dump_list_out, _) = run_faro(&["--db", db_str, "--json", "dump", "list"], &[], None);
    assert_eq!(dump_list_out.status.code(), Some(0));
    assert!(parse_json(&dump_list_out)["data"].as_array().unwrap().is_empty());
}

#[test]
fn cli_settings_get_set_reset_and_lists_habits_task_restore() {
    let tmp = TempDir::new("m7-settings-lists-habits");
    let db_path = tmp.path().join("faro.db");
    let db_str = db_path.to_str().unwrap();

    // 1. Settings get (all + short aliases)
    let (get_all, _) = run_faro(&["--db", db_str, "--json", "settings", "get"], &[], None);
    assert_eq!(
        get_all.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&get_all.stderr)
    );
    let get_all_json = parse_json(&get_all);
    assert_eq!(get_all_json["ok"], true);
    for section in [
        "theme",
        "local_appearance",
        "preferences",
        "reminder_settings",
        "ai_provider_public",
        "autostart",
    ] {
        assert!(
            get_all_json["data"].get(section).is_some(),
            "missing section {section}"
        );
    }

    let (get_local, _) = run_faro(
        &["--db", db_str, "--json", "settings", "get", "--section", "local"],
        &[],
        None,
    );
    assert_eq!(get_local.status.code(), Some(0));
    let get_local_json = parse_json(&get_local);
    assert!(get_local_json["data"].get("local_appearance").is_some());
    assert!(get_local_json["data"].get("theme").is_none());

    let (get_rem, _) = run_faro(
        &["--db", db_str, "--json", "settings", "get", "--section", "reminders"],
        &[],
        None,
    );
    assert_eq!(get_rem.status.code(), Some(0));
    assert!(parse_json(&get_rem)["data"].get("reminder_settings").is_some());

    // 2. Settings set via flags (including global --json)
    let (set_flags, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "settings",
            "set",
            "--color-mode",
            "dark",
            "--calendar-mode",
            "month",
            "--animation-level",
            "vivid",
            "--sound-preset",
            "marimba",
            "--strong-sound-preset",
            "zen_bowl",
            "--sound-volume",
            "0.55",
            "--win-toast",
            "false",
            "--win-popup",
            "true",
        ],
        &[],
        None,
    );
    assert_eq!(
        set_flags.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&set_flags.stderr)
    );
    let set_flags_json = parse_json(&set_flags);
    assert_eq!(set_flags_json["ok"], true);
    assert!(set_flags_json["batch_id"].as_str().is_some());
    assert_eq!(
        set_flags_json["data"]["theme"]["color_mode"],
        "dark"
    );
    assert_eq!(
        set_flags_json["data"]["preferences"]["desk_calendar_mode"],
        "month"
    );
    assert_eq!(
        set_flags_json["data"]["preferences"]["animation_level"],
        "vivid"
    );
    assert_eq!(
        set_flags_json["data"]["reminder_settings"]["sound_preset"],
        "marimba"
    );
    assert_eq!(
        set_flags_json["data"]["reminder_settings"]["strong_sound_preset"],
        "zen_bowl"
    );
    assert_eq!(
        set_flags_json["data"]["reminder_settings"]["windows_system_toast_enabled"],
        false
    );
    assert_eq!(
        set_flags_json["data"]["reminder_settings"]["windows_popup_enabled"],
        true
    );

    // 3. Settings set via --file and --json '<PATCH>' (plus rejection of ai_provider & empty args)
    let patch_file = tmp.path().join("patch.json");
    std::fs::write(
        &patch_file,
        serde_json::to_vec(&json!({
            "preferences": { "default_focus_minutes": 45 },
            "local_appearance": { "window_opacity": 0.6 }
        }))
        .unwrap(),
    )
    .unwrap();
    let (set_file, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "settings",
            "set",
            "--file",
            patch_file.to_str().unwrap(),
        ],
        &[],
        None,
    );
    assert_eq!(set_file.status.code(), Some(0));
    let set_file_json = parse_json(&set_file);
    assert_eq!(set_file_json["data"]["preferences"]["default_focus_minutes"], 45);
    assert_eq!(set_file_json["data"]["local_appearance"]["window_opacity"], 0.6);

    let (set_patch_json, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "settings",
            "set",
            "--json",
            r##"{"theme":{"accent_color":"#F97316"}}"##,
        ],
        &[],
        None,
    );
    assert_eq!(
        set_patch_json.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&set_patch_json.stderr)
    );
    assert_eq!(
        parse_json(&set_patch_json)["data"]["theme"]["accent_color"],
        "#F97316"
    );

    let (set_forbidden, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "settings",
            "set",
            "--json",
            r#"{"ai_provider":{"api_key":"sk-should-fail"}}"#,
        ],
        &[],
        None,
    );
    assert_eq!(set_forbidden.status.code(), Some(2));
    assert_eq!(parse_json(&set_forbidden)["ok"], false);

    let (set_empty, _) = run_faro(&["--db", db_str, "--json", "settings", "set"], &[], None);
    assert_eq!(set_empty.status.code(), Some(2));
    assert_eq!(parse_json(&set_empty)["ok"], false);

    // 4. Settings reset (short aliases + all)
    let (reset_local, _) = run_faro(
        &["--db", db_str, "--json", "settings", "reset", "--section", "local"],
        &[],
        None,
    );
    assert_eq!(reset_local.status.code(), Some(0));
    assert_eq!(
        parse_json(&reset_local)["data"]["local_appearance"]["window_opacity"],
        0.78
    );

    let (reset_theme, _) = run_faro(
        &["--db", db_str, "--json", "settings", "reset", "--section", "theme"],
        &[],
        None,
    );
    assert_eq!(reset_theme.status.code(), Some(0));
    assert_eq!(
        parse_json(&reset_theme)["data"]["theme"]["color_mode"],
        "system"
    );

    let (reset_rem, _) = run_faro(
        &["--db", db_str, "--json", "settings", "reset", "--section", "reminders"],
        &[],
        None,
    );
    assert_eq!(reset_rem.status.code(), Some(0));
    assert_eq!(
        parse_json(&reset_rem)["data"]["reminder_settings"]["sound_preset"],
        "chime_soft"
    );

    let (reset_all, _) = run_faro(
        &["--db", db_str, "--json", "settings", "reset", "--section", "all"],
        &[],
        None,
    );
    assert_eq!(reset_all.status.code(), Some(0));
    assert_eq!(
        parse_json(&reset_all)["data"]["preferences"]["default_focus_minutes"],
        25
    );

    // 5. `faro lists` CRUD (zero collision with `faro list`)
    let (list_add, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "lists",
            "add",
            "深度工作",
            "--color",
            "#3B82F6",
            "--icon",
            "zap",
        ],
        &[],
        None,
    );
    assert_eq!(
        list_add.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&list_add.stderr)
    );
    let list_id = parse_json(&list_add)["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (lists_ls, _) = run_faro(&["--db", db_str, "--json", "lists", "ls"], &[], None);
    assert_eq!(lists_ls.status.code(), Some(0));
    assert_eq!(parse_json(&lists_ls)["data"]["lists"].as_array().unwrap().len(), 1);

    let (list_upd, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "lists",
            "update",
            &list_id,
            "--name",
            "核心工作",
            "--clear-color",
        ],
        &[],
        None,
    );
    assert_eq!(list_upd.status.code(), Some(0));
    let list_upd_json = parse_json(&list_upd);
    assert_eq!(list_upd_json["data"]["name"], "核心工作");
    assert!(list_upd_json["data"]["color"].is_null());

    let (list_del, _) = run_faro(
        &["--db", db_str, "--json", "lists", "delete", &list_id],
        &[],
        None,
    );
    assert_eq!(list_del.status.code(), Some(0));
    let (lists_ls_after, _) = run_faro(&["--db", db_str, "--json", "lists", "ls"], &[], None);
    assert!(parse_json(&lists_ls_after)["data"]["lists"]
        .as_array()
        .unwrap()
        .is_empty());

    // 6. `faro habits` CRUD + checkin + archive + unarchive + `habit` alias + `status`
    let (h_add, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "habit",
            "add",
            "冥想",
            "--frequency",
            "daily",
            "--target",
            "2",
            "--section",
            "morning",
            "--reminder-time",
            "07:30",
            "--color",
            "#10B981",
        ],
        &[],
        None,
    );
    assert_eq!(
        h_add.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&h_add.stderr)
    );
    let habit_id = parse_json(&h_add)["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (h_upd, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "habits",
            "update",
            &habit_id,
            "--name",
            "晨间冥想",
            "--target",
            "1",
            "--clear-reminder-time",
        ],
        &[],
        None,
    );
    assert_eq!(h_upd.status.code(), Some(0));
    let h_upd_json = parse_json(&h_upd);
    assert_eq!(h_upd_json["data"]["name"], "晨间冥想");
    assert_eq!(h_upd_json["data"]["target_count"], 1);
    assert!(h_upd_json["data"]["reminder_time"].is_null());

    let (h_checkin, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "habits",
            "checkin",
            &habit_id,
            "--date",
            "2026-12-25",
            "--delta",
            "1",
        ],
        &[],
        None,
    );
    assert_eq!(h_checkin.status.code(), Some(0));
    assert_eq!(parse_json(&h_checkin)["data"]["completed"], true);

    let (h_status, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "habits",
            "status",
            "--date",
            "2026-12-25",
        ],
        &[],
        None,
    );
    assert_eq!(h_status.status.code(), Some(0));
    assert_eq!(parse_json(&h_status)["data"][0]["today_count"], 1);

    let (h_arch, _) = run_faro(
        &["--db", db_str, "--json", "habits", "archive", &habit_id],
        &[],
        None,
    );
    assert_eq!(h_arch.status.code(), Some(0));
    assert_eq!(parse_json(&h_arch)["data"]["is_archived"], true);

    let (h_ls_default, _) = run_faro(&["--db", db_str, "--json", "habits", "ls"], &[], None);
    assert!(parse_json(&h_ls_default)["data"]["habits"]
        .as_array()
        .unwrap()
        .is_empty());

    let (h_ls_all, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "habits",
            "ls",
            "--include-archived",
        ],
        &[],
        None,
    );
    assert_eq!(
        parse_json(&h_ls_all)["data"]["habits"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let (h_unarch, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "habits",
            "archive",
            &habit_id,
            "--unarchive",
        ],
        &[],
        None,
    );
    assert_eq!(h_unarch.status.code(), Some(0));
    assert_eq!(parse_json(&h_unarch)["data"]["is_archived"], false);

    // 7. `faro add/update --reminder-message` + `--clear-reminder-message` + `delete` + `task restore`
    let (t_add, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "add",
            "重要汇报",
            "--reminder-message",
            "先深呼吸，打开PPT第1页",
        ],
        &[],
        None,
    );
    assert_eq!(t_add.status.code(), Some(0));
    let t_add_json = parse_json(&t_add);
    let task_id = t_add_json["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(
        t_add_json["data"]["task"]["reminder_message"],
        "先深呼吸，打开PPT第1页"
    );

    let (t_upd, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "update",
            &task_id,
            "--reminder-message",
            "改为打开第2页",
        ],
        &[],
        None,
    );
    assert_eq!(t_upd.status.code(), Some(0));
    assert_eq!(
        parse_json(&t_upd)["data"]["task"]["reminder_message"],
        "改为打开第2页"
    );

    let (t_clear, _) = run_faro(
        &[
            "--db",
            db_str,
            "--json",
            "update",
            &task_id,
            "--clear-reminder-message",
        ],
        &[],
        None,
    );
    assert_eq!(t_clear.status.code(), Some(0));
    assert!(parse_json(&t_clear)["data"]["task"]["reminder_message"].is_null());

    let (t_del, _) = run_faro(&["--db", db_str, "--json", "delete", &task_id], &[], None);
    assert_eq!(t_del.status.code(), Some(0));

    let (t_restore, _) = run_faro(
        &["--db", db_str, "--json", "task", "restore", &task_id],
        &[],
        None,
    );
    assert_eq!(
        t_restore.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&t_restore.stderr)
    );
    let t_restore_json = parse_json(&t_restore);
    assert_eq!(t_restore_json["ok"], true);
    assert!(t_restore_json["data"]["task"]["deleted_at"].is_null());

    // Confirm `faro list` still works as task listing
    let (tasks_list, _) = run_faro(&["--db", db_str, "--json", "list"], &[], None);
    assert_eq!(tasks_list.status.code(), Some(0));
    let listed = parse_json(&tasks_list)["data"].as_array().unwrap().clone();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], task_id);
}

#[test]
fn cli_mcp_stdio_exposes_40_tools_and_faro_mcp_server_name() {
    let tmp = TempDir::new("faro-mcp-40");
    let db_path = tmp.path().join("faro.db");
    let db_str = db_path.to_str().unwrap();

    let rpc_stream = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "update_settings",
                "arguments": {
                    "ai_provider": { "api_key": "secret" }
                }
            }
        }),
    ]
    .iter()
    .map(|v| serde_json::to_string(v).unwrap())
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";

    let (mcp_out, _) = run_faro(&["--db", db_str, "mcp"], &[], Some(rpc_stream.as_bytes()));
    assert_eq!(
        mcp_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&mcp_out.stderr)
    );
    let stdout_text = String::from_utf8(mcp_out.stdout).unwrap();
    let lines: Vec<&str> = stdout_text.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 3, "got: {stdout_text}");

    let r_init: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(r_init["result"]["serverInfo"]["name"], "faro-mcp");

    let r_list: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(r_list["result"]["tools"].as_array().unwrap().len(), 40);

    let r_err: Value = serde_json::from_str(lines[2]).unwrap();
    assert_eq!(r_err["result"]["isError"], true);
}

#[test]
fn cli_mcp_stdio_proxies_to_live_ipc_server() {
    let tmp = TempDir::new("m7-mcp-proxy");
    let unused_db_path = tmp.path().join("must-not-be-created.db");
    let ipc_path = tmp.path().join("ipc.json");
    let token = "proxy-secret-token-456";

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock mcp server");
    listener.set_nonblocking(true).expect("set nonblocking");
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);
    let recorded = Arc::new(Mutex::new(Vec::<(String, String, Option<String>, String)>::new()));
    let recorded_clone = Arc::clone(&recorded);

    let handle = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !stop_clone.load(Ordering::Relaxed) && Instant::now() < deadline {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).expect("set blocking");
                    let (method, path, headers, body) = read_http_request(&mut stream);
                    let auth = headers
                        .iter()
                        .find(|(k, _)| k == "authorization")
                        .map(|(_, v)| v.clone());
                    recorded_clone
                        .lock()
                        .unwrap()
                        .push((method.clone(), path.clone(), auth.clone(), body.clone()));
                    if method == "GET" && path == "/health" {
                        write_http_json(&mut stream, "200 OK", r#"{"ok":true,"app":"faro"}"#);
                    } else if method == "POST" && path == "/mcp" {
                        assert_eq!(auth.as_deref(), Some("Bearer proxy-secret-token-456"));
                        let rpc: Value = serde_json::from_str(&body).unwrap();
                        if rpc.get("id").is_none()
                            || rpc["method"]
                                .as_str()
                                .is_some_and(|m| m.starts_with("notifications/"))
                        {
                            let resp = "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                            stream.write_all(resp.as_bytes()).unwrap();
                            stream.flush().unwrap();
                        } else {
                            let resp = json!({
                                "jsonrpc": "2.0",
                                "id": rpc["id"],
                                "result": { "proxied": true, "method": rpc["method"] }
                            });
                            write_http_json(&mut stream, "200 OK", &resp.to_string());
                        }
                    } else {
                        write_http_json(&mut stream, "404 Not Found", r#"{"ok":false}"#);
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(err) => panic!("mock mcp server accept failed: {err}"),
            }
        }
    });

    std::fs::write(
        &ipc_path,
        serde_json::to_string(&json!({
            "port": port,
            "token": token,
            "pid": std::process::id()
        }))
        .unwrap(),
    )
    .unwrap();

    let rpc_stream = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    ]
    .iter()
    .map(|v| serde_json::to_string(v).unwrap())
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";

    let (mcp_out, _) = run_faro(
        &["--db", unused_db_path.to_str().unwrap(), "mcp"],
        &[("FARO_IPC_FILE", ipc_path.to_str().unwrap())],
        Some(rpc_stream.as_bytes()),
    );
    stop.store(true, Ordering::Relaxed);
    handle.join().expect("mock mcp server thread");

    assert_eq!(
        mcp_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&mcp_out.stderr)
    );
    assert!(
        !unused_db_path.exists(),
        "local SQLite DB must not be opened when proxying MCP to live IPC host"
    );

    let stdout_text = String::from_utf8(mcp_out.stdout).unwrap();
    let lines: Vec<&str> = stdout_text.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 2, "expected 2 proxied responses, got: {stdout_text}");
    let r1: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(r1["id"], 1);
    assert_eq!(r1["result"]["proxied"], true);
    assert_eq!(r1["result"]["method"], "initialize");
    let r2: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(r2["id"], 2);
    assert_eq!(r2["result"]["proxied"], true);
    assert_eq!(r2["result"]["method"], "tools/list");

    let reqs = recorded.lock().unwrap();
    let mcp_posts: Vec<_> = reqs
        .iter()
        .filter(|(m, p, _, _)| m == "POST" && p == "/mcp")
        .collect();
    assert_eq!(mcp_posts.len(), 3);
    assert!(mcp_posts
        .iter()
        .all(|(_, _, auth, _)| auth.as_deref() == Some("Bearer proxy-secret-token-456")));
}

#[test]
fn cli_ai_hub_end_to_end_requests_policy_proposals_accept_reject() {
    let tmp = TempDir::new("faro-ai-cli");
    let db_path = tmp.path().join("faro.db");
    let db_str = db_path.to_str().unwrap();

    // Switch policy to approve
    let (pol_set, _) = run_faro(&["--db", db_str, "--json", "ai", "policy", "approve"], &[], None);
    assert_eq!(pol_set.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&pol_set.stderr));
    assert_eq!(parse_json(&pol_set)["data"]["write_policy"], "approve");

    // Create & list & cancel a request
    let (req_add, _) = run_faro(
        &["--db", db_str, "--json", "ai", "requests", "add", "整理本周复盘"],
        &[],
        None,
    );
    assert_eq!(req_add.status.code(), Some(0));
    let req_id = parse_json(&req_add)["data"]["id"].as_str().unwrap().to_string();

    let (req_ls, _) = run_faro(&["--db", db_str, "--json", "ai", "requests", "ls"], &[], None);
    assert_eq!(req_ls.status.code(), Some(0));
    assert_eq!(parse_json(&req_ls)["data"].as_array().unwrap().len(), 1);

    let (req_cancel, _) = run_faro(
        &["--db", db_str, "--json", "ai", "requests", "cancel", &req_id],
        &[],
        None,
    );
    assert_eq!(req_cancel.status.code(), Some(0));
    assert_eq!(parse_json(&req_cancel)["data"]["status"], "cancelled");

    // Queue two proposals via MCP stdio under approve
    let rpc_stream = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "create_task", "arguments": { "title": "提案任务A" } } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "create_task", "arguments": { "title": "提案任务B" } } }),
    ]
    .iter()
    .map(|v| serde_json::to_string(v).unwrap())
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    let (mcp_out, _) = run_faro(&["--db", db_str, "mcp"], &[], Some(rpc_stream.as_bytes()));
    assert_eq!(mcp_out.status.code(), Some(0));
    let mcp_lines: Vec<Value> = String::from_utf8(mcp_out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let p1 = mcp_lines[0]["result"]["structuredContent"]["proposal_id"]
        .as_str()
        .unwrap()
        .to_string();
    let p2 = mcp_lines[1]["result"]["structuredContent"]["proposal_id"]
        .as_str()
        .unwrap()
        .to_string();

    let (props_ls, _) = run_faro(&["--db", db_str, "--json", "ai", "proposals"], &[], None);
    assert_eq!(props_ls.status.code(), Some(0));
    assert_eq!(parse_json(&props_ls)["data"].as_array().unwrap().len(), 2);

    let (acc, _) = run_faro(&["--db", db_str, "--json", "ai", "accept", &p1], &[], None);
    assert_eq!(acc.status.code(), Some(0));
    assert_eq!(parse_json(&acc)["data"]["applied"], true);

    let (rej, _) = run_faro(&["--db", db_str, "--json", "ai", "reject", &p2], &[], None);
    assert_eq!(rej.status.code(), Some(0));
    assert_eq!(parse_json(&rej)["data"]["status"], "rejected");

    let (status_out, _) = run_faro(&["--db", db_str, "--json", "ai", "status"], &[], None);
    assert_eq!(status_out.status.code(), Some(0));
    let status = parse_json(&status_out)["data"].clone();
    assert_eq!(status["write_policy"], "approve");
    assert_eq!(status["tool_count"], 40);
    assert_eq!(status["pending_proposals"], 0);

    let (tasks_out, _) = run_faro(&["--db", db_str, "--json", "list", "--inbox"], &[], None);
    let tasks = parse_json(&tasks_out)["data"].as_array().unwrap().clone();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["title"], "提案任务A");
}
