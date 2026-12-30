//! Command line: `lanroll-server <command>`.
//!
//! ```text
//! lanroll-server init --config /etc/lanroll/config.toml
//! lanroll-server serve --config /etc/lanroll/config.toml
//! lanroll-server start --config /etc/lanroll/config.toml   (init, then serve; for containers)
//! lanroll-server hash-password            (reads the password from stdin)
//! ```

use std::io::{BufRead, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

use crate::{Config, ServerError};

/// What `main` should do after parsing.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// First-time setup.
    Init(PathBuf),
    /// Run the server.
    Serve(PathBuf),
    /// `init` (safe to repeat) and then `serve`, for containers that run one command.
    Start(PathBuf),
    /// Restart this program as the given unprivileged user and group id, then `start`.
    /// For NAS whose app scripts run as root.
    StartAs(u32, PathBuf),
    /// Print an Argon2id hash of a password read from stdin.
    HashPassword,
    /// Print usage.
    Help,
}

/// Usage text.
pub const USAGE: &str = "usage:
  lanroll-server init  --config <file>   set up the photo store, keys and database
  lanroll-server serve --config <file>   run the server
  lanroll-server start --config <file>   init (safe to repeat), then serve
  lanroll-server start --run-as <id> --config <file>   drop root first, then start
  lanroll-server hash-password           hash an admin password read from stdin
";

/// Parses arguments (without the program name).
pub fn parse(args: &[String]) -> Result<Command, ServerError> {
    let config_arg = |rest: &[String]| -> Result<PathBuf, ServerError> {
        match rest {
            [flag, path] if flag == "--config" => Ok(PathBuf::from(path)),
            _ => Err(ServerError::Config("expected --config <file>".into())),
        }
    };
    match args {
        [] => Ok(Command::Help),
        [cmd, rest @ ..] => match cmd.as_str() {
            "init" => Ok(Command::Init(config_arg(rest)?)),
            "serve" => Ok(Command::Serve(config_arg(rest)?)),
            "start" => match rest {
                [flag, id, rest @ ..] if flag == "--run-as" => {
                    Ok(Command::StartAs(unprivileged_id(id)?, config_arg(rest)?))
                }
                _ => Ok(Command::Start(config_arg(rest)?)),
            },
            "hash-password" if rest.is_empty() => Ok(Command::HashPassword),
            "help" | "--help" | "-h" => Ok(Command::Help),
            other => Err(ServerError::Config(format!("unknown command `{other}`"))),
        },
    }
}

/// A user id to drop to. Root is refused.
fn unprivileged_id(text: &str) -> Result<u32, ServerError> {
    match text.parse() {
        Ok(id) if id != 0 && id != u32::MAX => Ok(id),
        _ => Err(ServerError::Config("--run-as needs a user id other than root".into())),
    }
}

/// The command that runs this program again as `id`, with no extra groups:
/// the standard library clears them when it changes user from root.
pub fn as_user(program: &Path, id: u32, config: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.arg("start").arg("--config").arg(config).uid(id).gid(id);
    command
}

/// Runs every command except `serve` (which needs the async runtime; see `main.rs`).
/// Returns the process exit code.
pub fn run_sync(command: &Command, stdin: &mut dyn BufRead, out: &mut dyn Write) -> Result<i32, ServerError> {
    match command {
        Command::Help => {
            out.write_all(USAGE.as_bytes())?;
            Ok(0)
        }
        Command::HashPassword => {
            let mut line = zeroize::Zeroizing::new(String::new());
            stdin.read_line(&mut line)?;
            let password = line.trim_end_matches(['\r', '\n']);
            if password.chars().count() < 12 {
                return Err(ServerError::Config("use an admin password of at least 12 characters".into()));
            }
            writeln!(out, "{}", lanroll_core::secret::argon2_hash(password)?)?;
            Ok(0)
        }
        Command::Init(path) => {
            let config = Config::load(path)?;
            let adapter = config.select_adapter()?;
            let fingerprint = crate::init(&config, adapter.as_ref())?;
            writeln!(out, "Lanroll is set up using the `{}` adapter.", adapter.id())?;
            writeln!(out, "NAS key fingerprint: {fingerprint}")?;
            Ok(0)
        }
        Command::Serve(_) | Command::Start(_) | Command::StartAs(..) => {
            Err(ServerError::Config("serve must be run from main".into()))
        }
    }
}
