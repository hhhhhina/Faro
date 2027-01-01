mod commands;
mod ipc_client;
mod output;

use std::io::{self, BufRead, Write};

use clap::error::ErrorKind;
use clap::Parser;

use commands::{
    build_command, BackupCommands, Cli, Commands, OutputKind, SyncCommands, SyncLanCommands,
};
use faro_core::{
    discover_lan_hosts, handle_mcp_request_with_meta, CliEnvelope, FaroDb, IpcExecOutcome,
    McpScope,
};
use ipc_client::{execute_command, forward_mcp_via_ipc, resolve_db_path, CliMcpHostOps};
use output::{write_error, write_outcome};

fn normalize_settings_set_args(raw_args: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(raw_args.len());
    let mut i = 1usize; // skip argv[0]
    let mut saw_settings = false;
    let mut in_settings_set = false;
    if let Some(first) = raw_args.first() {
        out.push(first.clone());
    }
    while i < raw_args.len() {
        let arg = &raw_args[i];
        if arg == "--" {
            out.extend_from_slice(&raw_args[i..]);
            break;
        }
        if !in_settings_set {
            // Skip values belonging to option-taking global flags before subcommand discovery.
            if matches!(arg.as_str(), "--db" | "--tz") {
                out.push(arg.clone());
                if i + 1 < raw_args.len() {
                    out.push(raw_args[i + 1].clone());
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }
            if !arg.starts_with('-') {
                if !saw_settings && arg == "settings" {
                    saw_settings = true;
                } else if saw_settings && arg == "set" {
                    in_settings_set = true;
                }
            }
            out.push(arg.clone());
            i += 1;
            continue;
        }

        if let Some(val) = arg.strip_prefix("--json=") {
            out.push(format!("--patch-json={val}"));
            i += 1;
        } else if arg == "--json" {
            if let Some(next) = raw_args.get(i + 1) {
                if !next.starts_with('-') {
                    out.push("--patch-json".to_string());
                    out.push(next.clone());
                    i += 2;
                    continue;
                }
            }
            out.push(arg.clone());
            i += 1;
        } else {
            out.push(arg.clone());
            i += 1;
        }
    }
    out
}

const MAX_MCP_LINE_BYTES: usize = 16 * 1024 * 1024;

fn run_mcp_stdio(db_override: Option<&std::path::Path>) -> i32 {
    let mut lazy_local: Option<(FaroDb, CliMcpHostOps)> = None;

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let mut line = String::new();
    let mut first_line = true;

    loop {
        line.clear();
        let n = match io::Read::take(&mut reader, (MAX_MCP_LINE_BYTES + 1) as u64).read_line(&mut line) {
            Ok(n) => n,
            Err(err) => {
                let _ = writeln!(io::stderr(), "faro mcp stdin read error: {err}");
                return 1;
            }
        };
        if n == 0 {
            break;
        }
        if n > MAX_MCP_LINE_BYTES {
            let e = serde_json::json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Request line exceeds 16 MiB limit"}});
            let _ = writeln!(writer, "{e}");
            let _ = writer.flush();
            return 1;
        }
        let cleaned = if first_line {
            first_line = false;
            line.trim_start_matches('\u{feff}').trim()
        } else {
            line.trim()
        };
        if cleaned.is_empty() {
            continue;
        }

        let resp_opt = match serde_json::from_str::<serde_json::Value>(cleaned) {
            Ok(req) => {
                if let Some(proxied) = forward_mcp_via_ipc(db_override, &req) {
                    proxied
                } else {
                    if lazy_local.is_none() {
                        let db_path = match resolve_db_path(db_override) {
                            Ok(p) => p,
                            Err(msg) => {
                                let _ = writeln!(io::stderr(), "faro mcp error: {msg}");
                                return 1;
                            }
                        };
                        let db = match FaroDb::open(&db_path) {
                            Ok(db) => db,
                            Err(err) => {
                                let _ = writeln!(
                                    io::stderr(),
                                    "faro mcp error: failed to open database: {err}"
                                );
                                return 1;
                            }
                        };
                        let _ = faro_core::AiHubRepo::recover_interrupted_proposals(&db);
                        let host_ops = CliMcpHostOps::from_db(db_path, &db);
                        lazy_local = Some((db, host_ops));
                    }
                    let (db, host_ops) = lazy_local.as_ref().expect("lazy local db initialized");
                    handle_mcp_request_with_meta(db, McpScope::ReadWrite, req, host_ops).response
                }
            }
            Err(err) => Some(serde_json::json!({
                "jsonrpc": "2.0",
                "id": serde_json::Value::Null,
                "error": {
                    "code": -32700,
                    "message": format!("Parse error: {err}")
                }
            })),
        };

        if let Some(resp) = resp_opt {
            if let Ok(mut bytes) = serde_json::to_vec(&resp) {
                bytes.push(b'\n');
                if writer.write_all(&bytes).is_err() || writer.flush().is_err() {
                    break;
                }
            }
        }
    }
    0
}

pub fn run_cli() {
    let raw_args: Vec<String> = std::env::args().collect();
    let normalized_args = normalize_settings_set_args(&raw_args);
    let json_hint = normalized_args.iter().any(|a| a == "--json");

    let cli = match Cli::try_parse_from(&normalized_args) {
        Ok(cli) => cli,
        Err(err) => {
            let kind = err.kind();
            if matches!(kind, ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) {
                let _ = err.print();
                std::process::exit(0);
            }
            if json_hint {
                write_error(&err.to_string(), true);
            } else {
                let _ = err.print();
            }
            std::process::exit(2);
        }
    };

    if matches!(&cli.command, Commands::Mcp) {
        std::process::exit(run_mcp_stdio(cli.db.as_deref()));
    }

    if let Commands::Sync {
        command:
            SyncCommands::Lan {
                command: SyncLanCommands::Discover { timeout_ms },
            },
    } = &cli.command
    {
        let outcome = match discover_lan_hosts(*timeout_ms) {
            Ok(hosts) => match serde_json::to_value(hosts) {
                Ok(data) => IpcExecOutcome {
                    envelope: CliEnvelope::ok(data),
                    mutated: false,
                    exit_code: 0,
                },
                Err(err) => IpcExecOutcome {
                    envelope: CliEnvelope::err_msg(format!("serialization error: {err}")),
                    mutated: false,
                    exit_code: 1,
                },
            },
            Err(err) => IpcExecOutcome {
                envelope: CliEnvelope::err_msg(err.to_string()),
                mutated: false,
                exit_code: 1,
            },
        };
        write_outcome(&outcome, cli.json, OutputKind::SyncLanDiscover);
        std::process::exit(outcome.exit_code);
    }

    let (command, output_kind) = match build_command(&cli) {
        Ok(res) => res,
        Err(msg) => {
            write_error(&msg, cli.json);
            std::process::exit(2);
        }
    };

    let recovery_hint_only = matches!(
        &cli.command,
        Commands::Sync {
            command: SyncCommands::RecoveryCode {
                show: false,
                import: None,
            },
        }
    );

    let export_out_path = match &cli.command {
        Commands::Backup {
            command: BackupCommands::Export { out },
        } => out.clone(),
        _ => None,
    };

    let mut outcome = execute_command(cli.db.as_deref(), command);
    if outcome.envelope.ok && recovery_hint_only {
        let fp = outcome
            .envelope
            .data
            .as_ref()
            .and_then(|v| v.get("vault_fingerprint"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        outcome.envelope.data = Some(serde_json::json!({
            "vault_fingerprint": fp,
            "revealed": false,
            "hint": "Pass --show to reveal the recovery code, or --import <CODE> to import an existing recovery code.",
        }));
    }
    if outcome.envelope.ok {
        if let Some(out_path) = export_out_path {
            let json_text = match outcome
                .envelope
                .data
                .as_ref()
                .and_then(|v| v.get("json"))
                .and_then(|v| v.as_str())
            {
                Some(text) if !text.is_empty() => text.to_string(),
                _ => {
                    write_error(
                        "backup export response missing JSON payload",
                        cli.json,
                    );
                    std::process::exit(1);
                }
            };
            if let Some(parent) = out_path.parent() {
                if !parent.as_os_str().is_empty() {
                    if let Err(err) = std::fs::create_dir_all(parent) {
                        write_error(
                            &format!("failed to create directory '{}': {err}", parent.display()),
                            cli.json,
                        );
                        std::process::exit(1);
                    }
                }
            }
            let tmp_name = format!(
                ".{}.{}.tmp",
                out_path.file_name().and_then(|n| n.to_str()).unwrap_or("backup.json"),
                format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0))
            );
            let tmp_path = out_path.with_file_name(tmp_name);
            let write_res = (|| -> std::io::Result<()> {
                let mut f = std::fs::File::create(&tmp_path)?;
                f.write_all(json_text.as_bytes())?;
                f.sync_all()?;
                drop(f);
                std::fs::rename(&tmp_path, &out_path)
            })();
            if let Err(err) = write_res {
                let _ = std::fs::remove_file(&tmp_path);
                write_error(
                    &format!("failed to write backup file '{}': {err}", out_path.display()),
                    cli.json,
                );
                std::process::exit(1);
            }
            outcome.envelope.data = Some(serde_json::json!({
                "path": out_path.display().to_string(),
                "bytes": json_text.len(),
            }));
        }
    }
    write_outcome(&outcome, cli.json, output_kind);
    std::process::exit(outcome.exit_code);
}
