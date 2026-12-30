//! `nosysnooper`: the command line interface. It has no security logic of its own
//! and talks to the same service as the desktop app.

mod client;
mod commands;
mod fmt;
mod platform;

use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use client::{exit, Client, Fail};
use std::process::ExitCode;

const EXIT_HELP: &str = "Exit codes:
  0  success
  1  error
  2  bad arguments
  3  the NosySnooper service is not running
  4  PIN missing or wrong
  5  locked after too many wrong PINs
  6  no such incident or device
  7  status only: protection is on but degraded
  8  cancelled";

#[derive(Parser)]
#[command(name = "nosysnooper", version, about = "Control NosySnooper from the terminal. Catches the nosy ones.", after_help = EXIT_HELP)]
pub struct Cli {
    /// Print JSON instead of text
    #[arg(long, global = true)]
    pub json: bool,
    /// Read the PIN from the first line of standard input
    #[arg(long, global = true)]
    pub pin_stdin: bool,
    /// Do not ask before deleting or removing
    #[arg(short, long, global = true)]
    pub yes: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Show protection, service, camera and input status
    Status,
    /// Turn protection on
    Arm,
    /// Turn protection off (needs the PIN)
    Disarm,
    /// List, inspect, export and manage incidents
    Incidents {
        #[command(subcommand)]
        action: Option<IncidentCmd>,
        #[command(flatten)]
        filter: Filter,
    },
    /// List, pair and remove phones
    Devices {
        #[command(subcommand)]
        action: Option<DeviceCmd>,
    },
    /// Show or change settings
    Config {
        #[command(subcommand)]
        action: Option<ConfigCmd>,
    },
    /// Test or stop the alarms
    Alarm {
        #[command(subcommand)]
        action: AlarmCmd,
    },
    /// Set or change the PIN
    Pin {
        #[command(subcommand)]
        action: PinCmd,
    },
    /// Manage the background service
    Service {
        #[command(subcommand)]
        action: ServiceCmd,
    },
    /// Show the diagnostic log
    Logs {
        /// Number of lines
        #[arg(short = 'n', long, default_value_t = 50)]
        lines: usize,
        /// Show the system journal, which survives restarts
        #[arg(long)]
        journal: bool,
    },
    /// Print state changes and new incidents as they happen (Ctrl+C to stop)
    Watch,
    /// Show the version and system information
    Version,
    /// Print shell completions (bash, zsh, fish)
    Completions { shell: clap_complete::Shell },
}

#[derive(clap::Args, Default)]
pub struct Filter {
    /// Only this input source
    #[arg(long, value_enum)]
    pub source: Option<SourceArg>,
    /// Only this kind of record
    #[arg(long, value_enum)]
    pub kind: Option<KindArg>,
    /// Only on or after this date (YYYY-MM-DD)
    #[arg(long)]
    pub since: Option<String>,
    /// Only on or before this date (YYYY-MM-DD)
    #[arg(long)]
    pub until: Option<String>,
    /// What happened to paired phones, instead of this computer
    #[arg(long)]
    pub phones: bool,
    /// Only incidents not yet reviewed
    #[arg(long)]
    pub unreviewed: bool,
    /// At most this many
    #[arg(long, default_value_t = 50)]
    pub limit: usize,
    /// Only incidents with a photo, a video, or neither
    #[arg(long, value_enum)]
    pub media: Option<MediaArg>,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum SourceArg {
    Keyboard,
    Mouse,
    Touchpad,
    Touchscreen,
    Tablet,
    Other,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum KindArg {
    Interaction,
    System,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum MediaArg {
    Photo,
    Video,
    None,
}

#[derive(clap::Args)]
pub struct Targets {
    /// One or more ids
    #[arg(required_unless_present = "all", conflicts_with = "all")]
    pub ids: Vec<String>,
    /// Every one of them
    #[arg(long)]
    pub all: bool,
}

#[derive(Subcommand)]
pub enum IncidentCmd {
    /// Show one incident
    Show { id: String },
    /// Copy incidents, photos and videos to ~/Downloads
    Export(Targets),
    /// Mark incidents as reviewed
    Review(Targets),
    /// Add a note to incidents
    Note {
        #[command(flatten)]
        targets: Targets,
        /// The note to add
        #[arg(short, long)]
        text: String,
    },
    /// Permanently delete incidents, photos and videos
    Delete {
        #[command(flatten)]
        targets: Targets,
        /// Leave the copies that paired phones hold
        #[arg(long)]
        keep_on_phones: bool,
    },
}

#[derive(Subcommand)]
pub enum DeviceCmd {
    /// List paired phones
    List,
    /// Pair a phone by QR code
    #[command(visible_alias = "register")]
    Pair,
    /// Remove paired phones
    Remove(Targets),
    /// Turn notifications for one phone on or off
    Notify { id: String, state: OnOff },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum OnOff {
    On,
    Off,
}

#[derive(Subcommand)]
pub enum ConfigCmd {
    /// Show every setting
    Show,
    /// Show one setting
    Get { key: String },
    /// Change one setting, for example: config set pc_alarm on
    Set { key: String, value: String },
}

#[derive(Subcommand)]
pub enum AlarmCmd {
    /// Play the computer alarm, or send a test to phones with --phone
    Test {
        #[arg(long)]
        phone: bool,
    },
    /// Stop the computer alarm and any phone test
    Stop,
}

#[derive(Subcommand)]
pub enum PinCmd {
    /// Set or change the PIN
    Set,
}

#[derive(Subcommand, Clone, Copy)]
pub enum ServiceCmd {
    /// Show whether the services are running
    Status,
    Start,
    /// Stop the user service (disarm first)
    Stop,
    /// Restart the user service (disarm first)
    Restart,
}

fn run(cli: Cli) -> Result<u8, Fail> {
    if let Command::Completions { shell } = cli.command {
        clap_complete::generate(shell, &mut Cli::command(), "nosysnooper", &mut std::io::stdout());
        return Ok(0);
    }
    let client = Client::new(cli.pin_stdin);
    commands::run(&client, &cli)
}

fn main() -> ExitCode {
    platform::end_quietly_on_closed_pipe();
    let cli = Cli::parse();
    let json = cli.json;
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(f) => {
            if json {
                println!("{}", serde_json::json!({ "ok": false, "code": f.code, "error": f.message }));
            } else {
                eprintln!("nosysnooper: {}", fmt::clean(&f.message));
            }
            ExitCode::from(f.exit_code().max(exit::ERROR))
        }
    }
}
