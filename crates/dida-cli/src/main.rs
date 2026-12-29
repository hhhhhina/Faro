mod commands;
mod ipc_client;
mod output;

use clap::error::ErrorKind;
use clap::Parser;

use commands::{
    build_command, BackupCommands, Cli, Commands, OutputKind, SyncCommands, SyncLanCommands,
};
use dida_core::{discover_lan_hosts, CliEnvelope, IpcExecOutcome};
use ipc_client::execute_command;
use output::{write_error, write_outcome};

fn main() {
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
