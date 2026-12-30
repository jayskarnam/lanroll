//! `lanroll-server` entry point. Only wiring lives here; all logic is in the
//! library so it can be tested (docs/TESTING.md allows excluding `main`).
#![forbid(unsafe_code)]

use std::io::{self, BufRead};
use std::os::unix::process::CommandExt;
use std::process::ExitCode;
use std::sync::Arc;

use lanroll_server::cli::{self, Command};
use lanroll_server::{App, Config};

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = cli::parse(&args).and_then(|command| match command {
        Command::Serve(path) => serve(&path),
        Command::Start(path) => {
            cli::run_sync(&Command::Init(path.clone()), &mut io::empty(), &mut io::stdout())?;
            serve(&path)
        }
        // `exec` only returns if it failed, so the server never carries on as root.
        Command::StartAs(id, path) => Err(cli::as_user(&std::env::current_exe()?, id, &path).exec().into()),
        other => cli::run_sync(&other, &mut io::stdin().lock() as &mut dyn BufRead, &mut io::stdout()),
    });
    match result {
        Ok(0) => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e}\n\n{}", cli::USAGE);
            ExitCode::FAILURE
        }
    }
}

fn serve(path: &std::path::Path) -> Result<i32, lanroll_server::ServerError> {
    let config = Config::load(path)?;
    let adapter = config.select_adapter()?;
    let app = App::start(config, adapter.as_ref(), Arc::new(lanroll_core::SystemClock))?;
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async move {
        let (tx, rx) = tokio::sync::watch::channel(false);
        app.run(rx).await?;
        let _ = tokio::signal::ctrl_c().await;
        let _ = tx.send(true);
        Ok(0)
    })
}
