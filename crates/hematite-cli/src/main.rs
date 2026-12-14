//! `hematite` — the command-line front end.
//!
//! Every command supports `--json` so the same engine can be driven by scripts
//! and by agents. Human output is the default because people read it first.

use anyhow::Result;
use clap::{Parser, Subcommand};
use hematite_android::{AdbClient, Contact, Device, DeviceState, Message};
use hematite_core::doctor;
use std::path::PathBuf;
use std::process::ExitCode;

/// How many rows a human-readable listing shows before summarising the rest.
const PREVIEW_LIMIT: usize = 20;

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
    /// List connected Android phones and what state they are in.
    Devices,
    /// Read contacts from a phone.
    Contacts {
        /// Phone serial. Optional when exactly one phone is connected.
        #[arg(long)]
        serial: Option<String>,
        /// Also write the contacts to this file as JSON.
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
    },
    /// Read text messages from a phone.
    Messages {
        /// Phone serial. Optional when exactly one phone is connected.
        #[arg(long)]
        serial: Option<String>,
        /// Also write the messages to this file as JSON.
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,
    },
    /// Copy photos (and optionally videos) from a phone.
    Photos {
        /// Phone serial. Optional when exactly one phone is connected.
        #[arg(long)]
        serial: Option<String>,
        /// Folder to copy into.
        #[arg(long, value_name = "DIR", default_value = "photos")]
        out: PathBuf,
        /// Copy at most this many files.
        #[arg(long)]
        limit: Option<usize>,
        /// Include videos as well as photos.
        #[arg(long)]
        videos: bool,
    },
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
        Command::Doctor => doctor_command(cli.json),
        Command::Devices => devices_command(cli.json),
        Command::Contacts { serial, out } => contacts_command(cli.json, serial, out),
        Command::Messages { serial, out } => messages_command(cli.json, serial, out),
        Command::Photos {
            serial,
            out,
            limit,
            videos,
        } => photos_command(cli.json, serial, out, limit, videos),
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

fn contacts_command(json: bool, serial: Option<String>, out: Option<PathBuf>) -> Result<ExitCode> {
    let client = AdbClient::local();

    let serial = match resolve_serial(&client, serial) {
        Ok(serial) => serial,
        Err(message) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": false,
                        "error": message,
                    }))?
                );
            } else {
                eprintln!("{message}");
            }
            return Ok(ExitCode::FAILURE);
        }
    };

    let contacts = client.contacts(&serial)?;

    if let Some(path) = out.as_deref() {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(&contacts)?)?;
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&contacts)?);
    } else {
        print_contacts(&serial, &contacts);
        if let Some(path) = out {
            println!("\nSaved to {}", path.display());
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn photos_command(
    json: bool,
    serial: Option<String>,
    out: PathBuf,
    limit: Option<usize>,
    videos: bool,
) -> Result<ExitCode> {
    use hematite_android::human_size;
    use std::fs::File;

    let client = AdbClient::local();

    let serial = match resolve_serial(&client, serial) {
        Ok(serial) => serial,
        Err(message) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": false,
                        "error": message,
                    }))?
                );
            } else {
                eprintln!("{message}");
            }
            return Ok(ExitCode::FAILURE);
        }
    };

    let mut items = client.photos(&serial)?;
    if videos {
        items.extend(client.videos(&serial)?);
    }
    if let Some(limit) = limit {
        items.truncate(limit);
    }

    std::fs::create_dir_all(&out)?;

    let total = items.len();
    let mut copied = 0_usize;
    let mut skipped = 0_usize;
    let mut failed = 0_usize;
    let mut bytes = 0_u64;

    for (index, item) in items.iter().enumerate() {
        let destination = out.join(item.file_name());
        let position = index + 1;

        if let Ok(metadata) = std::fs::metadata(&destination)
            && metadata.len() == item.size
            && item.size > 0
        {
            skipped += 1;
            if !json {
                println!("  [{position}/{total}] {} already here", item.file_name());
            }
            continue;
        }

        match File::create(&destination) {
            Ok(mut file) => match client.pull_to(&serial, &item.path, &mut file) {
                Ok(written) => {
                    copied += 1;
                    bytes += written;
                    if !json {
                        println!(
                            "  [{position}/{total}] {} ({})",
                            item.file_name(),
                            human_size(written)
                        );
                    }
                }
                Err(err) => {
                    failed += 1;
                    let _ = std::fs::remove_file(&destination);
                    if !json {
                        println!("  [{position}/{total}] {} failed: {err}", item.file_name());
                    }
                }
            },
            Err(err) => {
                failed += 1;
                if !json {
                    println!(
                        "  [{position}/{total}] {} cannot be written: {err}",
                        item.file_name()
                    );
                }
            }
        }
    }

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": failed == 0,
                "copied": copied,
                "skipped": skipped,
                "failed": failed,
                "bytes": bytes,
                "destination": out.display().to_string(),
            }))?
        );
    } else {
        println!();
        println!(
            "Copied {copied}, skipped {skipped}, failed {failed} ({} total) into {}",
            human_size(bytes),
            out.display()
        );
    }

    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn print_contacts(serial: &str, contacts: &[Contact]) {
    if contacts.is_empty() {
        println!("No contacts found on {serial}.");
        return;
    }
    println!("{} contacts on {serial}\n", contacts.len());
    let width = contacts
        .iter()
        .map(|c| c.name.len())
        .max()
        .unwrap_or(0)
        .min(40);
    for contact in contacts.iter().take(PREVIEW_LIMIT) {
        println!("  {:<width$}  {}", contact.name, contact.number);
    }
    print_remainder(contacts.len());
}

fn messages_command(json: bool, serial: Option<String>, out: Option<PathBuf>) -> Result<ExitCode> {
    let client = AdbClient::local();

    let serial = match resolve_serial(&client, serial) {
        Ok(serial) => serial,
        Err(message) => {
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": false,
                        "error": message,
                    }))?
                );
            } else {
                eprintln!("{message}");
            }
            return Ok(ExitCode::FAILURE);
        }
    };

    let messages = client.messages(&serial)?;

    if let Some(path) = out.as_deref() {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(&messages)?)?;
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&messages)?);
    } else {
        print_messages(&serial, &messages);
        if let Some(path) = out {
            println!("\nSaved to {}", path.display());
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn print_messages(serial: &str, messages: &[Message]) {
    use hematite_android::Direction;

    if messages.is_empty() {
        println!("No messages found on {serial}.");
        return;
    }
    let incoming = messages
        .iter()
        .filter(|m| m.direction == Direction::Incoming)
        .count();
    let outgoing = messages
        .iter()
        .filter(|m| m.direction == Direction::Outgoing)
        .count();
    println!(
        "{} messages on {serial} ({incoming} received, {outgoing} sent)\n",
        messages.len()
    );

    for message in messages.iter().take(PREVIEW_LIMIT) {
        let arrow = if message.direction == Direction::Incoming {
            "<-"
        } else {
            "->"
        };
        let first_line = message.body.lines().next().unwrap_or_default();
        println!("  {arrow} {:<18} {}", message.address, first_line);
    }
    print_remainder(messages.len());
}

fn print_remainder(total: usize) {
    if total > PREVIEW_LIMIT {
        println!(
            "\n  ... and {} more. Use --json or --out to get everything.",
            total - PREVIEW_LIMIT
        );
    }
}

fn resolve_serial(client: &AdbClient, requested: Option<String>) -> Result<String, String> {
    if let Some(serial) = requested {
        return Ok(serial);
    }
    let devices = client.devices().map_err(|err| err.to_string())?;
    let usable: Vec<_> = devices.iter().filter(|d| d.state.is_usable()).collect();
    match usable.as_slice() {
        [] => Err(
            "No phone is ready. Connect one with a cable and allow the debugging prompt on the phone."
                .to_owned(),
        ),
        [only] => Ok(only.serial.clone()),
        many => {
            let names: Vec<_> = many.iter().map(|d| d.serial.as_str()).collect();
            Err(format!(
                "Several phones are connected: {}. Choose one with --serial.",
                names.join(", ")
            ))
        }
    }
}

fn doctor_command(json: bool) -> Result<ExitCode> {
    let report = doctor::run();

    if json {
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

fn devices_command(json: bool) -> Result<ExitCode> {
    let client = AdbClient::local();
    match client.devices() {
        Ok(devices) => {
            if json {
                let payload = serde_json::json!({ "ok": true, "devices": devices });
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                print_devices(&devices);
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(err) => {
            if json {
                let payload = serde_json::json!({
                    "ok": false,
                    "error": err.to_string(),
                });
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                eprintln!("{err}");
            }
            Ok(ExitCode::FAILURE)
        }
    }
}

fn print_devices(devices: &[Device]) {
    if devices.is_empty() {
        println!("No phones found.");
        println!();
        println!("Connect a phone with a USB cable, then on the phone open");
        println!("  Settings > Developer options and turn on USB debugging.");
        println!("A prompt will appear on the phone: allow this computer.");
        return;
    }

    println!(
        "{} phone{} connected\n",
        devices.len(),
        if devices.len() == 1 { "" } else { "s" }
    );
    for device in devices {
        println!("  {:<24} {}", device.serial, explain(&device.state));
    }
}

fn explain(state: &DeviceState) -> &'static str {
    match state {
        DeviceState::Device => "ready",
        DeviceState::Unauthorized => "waiting for you to allow this computer on the phone",
        DeviceState::Offline => "not responding; try another cable or port",
        DeviceState::Recovery => "in recovery mode",
        DeviceState::Bootloader => "in the bootloader; Android is not running",
        DeviceState::Sideload => "waiting for an update package",
        DeviceState::Other(_) => "in an unrecognised state",
    }
}
