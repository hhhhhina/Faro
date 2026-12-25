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
            "dida-cli-{prefix}-{}-{nanos}",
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

fn dida_bin() -> &'static str {
    env!("CARGO_BIN_EXE_dida")
}

fn run_dida(
    args: &[&str],
    envs: &[(&str, &str)],
    stdin_bytes: Option<&[u8]>,
) -> (Output, Duration) {
    let mut cmd = Command::new(dida_bin());
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if stdin_bytes.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    cmd.env_remove("DIDA_IPC_FILE");
    cmd.env_remove("DIDA_DB_PATH");
    for (k, v) in envs {
        cmd.env(k, v);
    }

    let start = Instant::now();
    let mut child = cmd.spawn().expect("spawn dida binary");
    if let Some(bytes) = stdin_bytes {
        child
            .stdin
            .as_mut()
            .expect("stdin pipe")
            .write_all(bytes)
            .expect("write stdin");
    }
    let output = child.wait_with_output().expect("wait for dida");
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
    let db_path = tmp.path().join("dida.db");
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
    let envs = [("DIDA_IPC_FILE", ipc_str)];

    // Warm up OS loader / AV scan on freshly linked debug binary before timing IPC fallback.
    let _ = run_dida(&["--version"], &[], None);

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

    let (batch_out, elapsed) = run_dida(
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

    let (agenda_out, _) = run_dida(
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

    let (undo_out, _) = run_dida(&["--db", db_str, "--json", "undo", &batch_id], &envs, None);
    assert_eq!(undo_out.status.code(), Some(0));
    let undo_json = parse_json(&undo_out);
    assert_eq!(undo_json["ok"], true);
    assert_eq!(undo_json["batch_id"], batch_id);

    // Second undo on same batch_id returns exit code 2
    let (undo2_out, _) = run_dida(&["--db", db_str, "--json", "undo", &batch_id], &envs, None);
    assert_eq!(undo2_out.status.code(), Some(2));
    let undo2_json = parse_json(&undo2_out);
    assert_eq!(undo2_json["ok"], false);
    assert!(undo2_json["error"].as_str().unwrap_or("").contains("already undone"));

    let (agenda_after, _) = run_dida(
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
    let db_path = tmp.path().join("dida.db");
    let db_str = db_path.to_str().unwrap();

    let (add1, _) = run_dida(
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
    let (add2, _) = run_dida(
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
    let (dry, _) = run_dida(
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
    let (list_out, _) = run_dida(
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
                        write_http_json(&mut stream, "200 OK", r#"{"ok":true,"app":"didalike"}"#);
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

    let (out, _) = run_dida(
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
        &[("DIDA_IPC_FILE", ipc_path.to_str().unwrap())],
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
    let db_path = tmp.path().join("dida.db");
    let fake_appdata = tmp.path().join("appdata");
    let dida_dir = fake_appdata.join("DidaLike");
    std::fs::create_dir_all(&dida_dir).unwrap();

    // Start a listener on fake APPDATA ipc.json and verify it is NOT hit when --db is passed
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::fs::write(
        dida_dir.join("ipc.json"),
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
    let (add_out, _) = run_dida(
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
    let (show_out, _) = run_dida(&["--db", db_str, "show", &task_id, "--json"], &envs, None);
    assert_eq!(show_out.status.code(), Some(0));
    let show_json = parse_json(&show_out);
    assert_eq!(show_json["data"]["title"], "Plan Sprint");
    assert_eq!(show_json["data"]["priority"], "high");
    assert_eq!(show_json["data"]["tags"], json!(["work"]));
    assert_eq!(show_json["data"]["reminders"].as_array().unwrap().len(), 2);

    // free-slots
    let (slots_out, _) = run_dida(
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
    let (habits_out, _) = run_dida(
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
    let (focus_out, _) = run_dida(
        &["--db", db_str, "focus", "stats", "--range", "7d", "--json"],
        &envs,
        None,
    );
    assert_eq!(focus_out.status.code(), Some(0));
    assert_eq!(parse_json(&focus_out)["data"]["session_count"], 0);

    // update + reschedule + done + delete + batch --file + history
    let (upd_out, _) = run_dida(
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

    let (resched_out, _) = run_dida(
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

    let (done_out, _) = run_dida(&["--db", db_str, "done", &task_id, "--json"], &envs, None);
    assert_eq!(done_out.status.code(), Some(0));
    assert_eq!(parse_json(&done_out)["data"]["task"]["status"], "done");

    let (del_out, _) = run_dida(&["--db", db_str, "delete", &task_id, "--json"], &envs, None);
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
    let (bf_out, _) = run_dida(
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

    let (hist_out, _) = run_dida(
        &["--db", db_str, "history", "--limit", "10", "--json"],
        &envs,
        None,
    );
    assert_eq!(hist_out.status.code(), Some(0));
    let hist = parse_json(&hist_out)["data"].as_array().unwrap().clone();
    assert!(hist.len() >= 6);
    assert_eq!(hist[0]["summary"], "File batch plan");

    // Non-JSON smoke test
    let (human_out, _) = run_dida(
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
    let db_path = tmp.path().join("dida.db");
    let db_str = db_path.to_str().unwrap();

    // Seed one task on 2026-12-25 (with notes & recurrence) and one on 2026-12-28.
    let (add_dec25, _) = run_dida(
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

    let (add_dec28, _) = run_dida(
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

    // `dida list --date <DATE>` without `--today`/`--next7` filters as today view for that date.
    let (list_date, _) = run_dida(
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
        let (bad_list, _) = run_dida(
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
    let (upd_out, _) = run_dida(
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

    let (show_after, _) = run_dida(&["--db", db_str, "show", &task_id, "--json"], &[], None);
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
    let (clear_out, _) = run_dida(
        &["--db", db_str, "batch", "--stdin", "--json"],
        &[],
        Some(&clear_payload),
    );
    assert_eq!(clear_out.status.code(), Some(0));
    let (show_cleared, _) = run_dida(&["--db", db_str, "show", &task_id, "--json"], &[], None);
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
    let (bad_add_out, _) = run_dida(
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
    let (bad_upd_out, _) = run_dida(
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

    let (out, _) = run_dida(
        &[
            "--db",
            db_path.to_str().unwrap(),
            "add",
            "Fallback Task",
            "--start",
            "2026-12-25",
            "--json",
        ],
        &[("DIDA_IPC_FILE", ipc_path.to_str().unwrap())],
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
    let db_path = tmp.path().join("dida.db");
    let db_str = db_path.to_str().unwrap();

    let mut payload = b"\xef\xbb\xbf".to_vec();
    payload.extend_from_slice(
        serde_json::to_vec(&json!([
            { "op": "add", "title": "BOM Task", "start_date": "2026-12-25" }
        ]))
        .unwrap()
        .as_slice(),
    );

    let (out, _) = run_dida(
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
    let db_path = tmp.path().join("dida.db");
    let db_str = db_path.to_str().unwrap();

    let (a1, _) = run_dida(
        &["--db", db_str, "add", "Task A", "--tag", "工作", "--tag", "beta", "--json"],
        &[],
        None,
    );
    assert_eq!(a1.status.code(), Some(0));
    let (a2, _) = run_dida(
        &["--db", db_str, "add", "Task B", "--tag", "工作", "--tag", "Alpha", "--json"],
        &[],
        None,
    );
    assert_eq!(a2.status.code(), Some(0));
    let (a3, _) = run_dida(
        &["--db", db_str, "add", "Task Done", "--tag", "工作", "--tag", "doneonly", "--json"],
        &[],
        None,
    );
    let done_id = parse_json(&a3)["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(
        run_dida(&["--db", db_str, "done", &done_id, "--json"], &[], None)
            .0
            .status
            .code(),
        Some(0)
    );

    let (tags_json_out, _) = run_dida(&["--db", db_str, "tags", "--json"], &[], None);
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

    let (tags_human_out, _) = run_dida(&["--db", db_str, "tags"], &[], None);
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
    let (dry_csv, _) = run_dida(
        &["--db", src_str, "import", "ticktick", "--file", csv_str, "--dry-run", "--json"],
        &[],
        None,
    );
    assert_eq!(dry_csv.status.code(), Some(0));
    let dry_json = parse_json(&dry_csv);
    assert_eq!(dry_json["data"]["format"], "ticktick_csv");
    assert_eq!(dry_json["data"]["total_items"], 2);
    assert_eq!(dry_json["data"]["subtask_count"], 1);
    let (empty_list, _) = run_dida(&["--db", src_str, "list", "--json"], &[], None);
    assert_eq!(parse_json(&empty_list)["data"].as_array().unwrap().len(), 0);

    // Real import creates list + parent + linked child.
    let (imp_csv, _) = run_dida(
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
    let (dup_csv, _) = run_dida(
        &["--db", src_str, "import", "ticktick", "--file", csv_str, "--json"],
        &[],
        None,
    );
    assert_eq!(parse_json(&dup_csv)["data"]["skipped_duplicates"], 2);
    let (allow_csv, _) = run_dida(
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
    let (dry_ics, _) = run_dida(
        &[
            "--db", src_str, "import", "ics", "--file", ics_str, "--list", "Work", "--dry-run",
            "--json",
        ],
        &[],
        None,
    );
    assert_eq!(dry_ics.status.code(), Some(0));
    assert_eq!(parse_json(&dry_ics)["data"]["total_items"], 1);

    let (imp_ics, _) = run_dida(
        &["--db", src_str, "import", "ics", "--file", ics_str, "--list", "Work", "--json"],
        &[],
        None,
    );
    assert_eq!(imp_ics.status.code(), Some(0));
    assert_eq!(parse_json(&imp_ics)["data"]["imported_tasks"], 1);

    // 3. Export full backup JSON to --out file and restore into fresh DB in replace mode.
    let (exp_out, _) = run_dida(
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
    let (seed_dst, _) = run_dida(&["--db", dst_str, "add", "Stale", "--json"], &[], None);
    assert_eq!(seed_dst.status.code(), Some(0));

    let (restore_out, _) = run_dida(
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

    let (dst_list, _) = run_dida(&["--db", dst_str, "list", "--json"], &[], None);
    let dst_tasks = parse_json(&dst_list)["data"].as_array().unwrap().clone();
    assert_eq!(dst_tasks.len(), 5);
    assert!(dst_tasks.iter().all(|t| t["title"] != "Stale"));
    assert!(dst_tasks.iter().any(|t| t["title"] == "Team Sync"));

    // Invalid restore mode returns exit code 2.
    let (bad_mode, _) = run_dida(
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
                        write_http_json(&mut stream, "200 OK", r#"{"ok":true,"app":"didalike"}"#);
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

    let (out, _) = run_dida(
        &[
            "import",
            "ticktick",
            "--file",
            csv_file.to_str().unwrap(),
            "--json",
        ],
        &[("DIDA_IPC_FILE", ipc_path.to_str().unwrap())],
        None,
    );
    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();

    assert_eq!(out.status.code(), Some(0));
    assert_eq!(seen_cmd_type.lock().unwrap().as_deref(), Some("import_ticktick"));
}
