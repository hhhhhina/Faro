mod commands;
mod ipc_client;
mod output;

use std::io::{self, BufRead, Write};

use clap::error::ErrorKind;
use clap::Parser;

use commands::{
    build_command, BackupCommands, Cli, Commands, OutputKind, SyncCommands, SyncLanCommands,
};
use dida_core::{
    discover_lan_hosts, handle_mcp_request, CliEnvelope, DidaDb, IpcExecOutcome, McpScope,
};
use ipc_client::{execute_command, resolve_db_path};
use output::{write_error, write_outcome};

fn run_mcp_stdio(db_override: Option<&std::path::Path>) -> i32 {
    let db_path = match resolve_db_path(db_override) {
        Ok(p) => p,
        Err(msg) => {
            let _ = writeln!(io::stderr(), "faro mcp error: {msg}");
            return 1;
        }
    };
    let db = match DidaDb::open(&db_path) {
        Ok(db) => db,
        Err(err) => {
            let _ = writeln!(io::stderr(), "faro mcp error: failed to open database: {err}");
            return 1;
        }
    };

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let mut line = String::new();
    let mut first_line = true;

    loop {
        line.clear();
        let n = match reader.read_line(&mut line) {
            Ok(n) => n,
            Err(err) => {
                let _ = writeln!(io::stderr(), "faro mcp stdin read error: {err}");
                return 1;
            }
        };
        if n == 0 {
            break;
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
            Ok(req) => handle_mcp_request(&db, McpScope::ReadWrite, req),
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
    let json_hint = raw_args.iter().any(|a| a == "--json");

    let cli = match Cli::try_parse_from(&raw_args) {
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
            if let Err(err) = std::fs::write(&out_path, json_text.as_bytes()) {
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
