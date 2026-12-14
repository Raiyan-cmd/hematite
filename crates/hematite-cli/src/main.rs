//! `hematite` — the command-line front end.
//!
//! Every command supports `--json` so the same engine can be driven by scripts
//! and by agents. Human output is the default because people read it first.

use anyhow::Result;
use clap::{Parser, Subcommand};
use hematite_core::doctor;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    name = "hematite",
    version,
    about = "Move your data between Android phones and your PC."
)]
struct Cli {
    /// Print machine-readable JSON instead of a human-readable report.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check whether this machine is ready to transfer.
    Doctor,
    /// Print version and build information.
    Version,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if !cli.json {
        init_tracing();
    }

    match run(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_env("HEMATITE_LOG").unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .without_time()
        .try_init();
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Doctor => doctor_command(&cli.json),
        Command::Version => version(cli.json),
    }
}

fn version(json: bool) -> Result<ExitCode> {
    if json {
        let payload = serde_json::json!({
            "name": "hematite",
            "version": hematite_core::VERSION,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        println!("hematite {}", hematite_core::VERSION);
        println!("{} / {}", std::env::consts::OS, std::env::consts::ARCH);
    }
    Ok(ExitCode::SUCCESS)
}

fn doctor_command(json: &bool) -> Result<ExitCode> {
    let report = doctor::run();

    if *json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("Hematite {} readiness check\n", report.version);
        for check in &report.checks {
            println!(
                "  {:<10} {:<5} {}",
                check.name,
                check.status.to_string(),
                check.detail
            );
        }
        println!();
        if report.ok {
            println!("Ready. Plug in an Android phone with USB debugging enabled.");
        } else {
            println!("Not ready yet. Fix the lines marked `fail` above.");
        }
    }

    Ok(if report.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
