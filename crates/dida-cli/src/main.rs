mod commands;
mod ipc_client;
mod output;

use clap::error::ErrorKind;
use clap::Parser;

use commands::{build_command, Cli};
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

    let (command, output_kind) = match build_command(&cli) {
        Ok(res) => res,
        Err(msg) => {
            write_error(&msg, cli.json);
            std::process::exit(2);
        }
    };

    let outcome = execute_command(cli.db.as_deref(), command);
    write_outcome(&outcome, cli.json, output_kind);
    std::process::exit(outcome.exit_code);
}
