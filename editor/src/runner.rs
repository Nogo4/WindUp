//! Starting and stopping WindUp itself.

use std::fs::File;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, bail, ensure};
use windup::platform::instance;

const START_TIMEOUT: Duration = Duration::from_secs(10);
/// It must still run this long after it started: one that cannot draw gives up at once.
const SETTLE: Duration = Duration::from_millis(800);
const STOP_TIMEOUT: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(50);
/// WindUp is a console program: without this, a terminal would open with it.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub use instance::is_running;

/// Starts WindUp with this config. Its messages go to `%LOCALAPPDATA%\windup\windup.log`.
pub fn start(config: &Path) -> anyhow::Result<()> {
    ensure!(!is_running(), "WindUp is already running");
    let program = program()?;
    let log = log_path()?;
    let output = File::create(&log).with_context(|| format!("creating {}", log.display()))?;
    let child = Command::new(&program)
        .arg("--config")
        .arg(config)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(output)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .with_context(|| format!("starting {}", program.display()))?;
    wait_until_started(child).with_context(|| format!("see {}", log.display()))
}

/// Stops WindUp and waits until it has put the taskbar, the windows and the wallpapers back.
pub fn stop() -> anyhow::Result<()> {
    instance::stop(STOP_TIMEOUT).map(|_| ())
}

fn wait_until_started(mut child: Child) -> anyhow::Result<()> {
    let start = Instant::now();
    let mut running_since = None;
    loop {
        if let Some(status) = child.try_wait()? {
            bail!("WindUp stopped as soon as it started ({status})");
        }
        if is_running() {
            let since = *running_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= SETTLE {
                return Ok(());
            }
        } else if start.elapsed() > START_TIMEOUT {
            bail!("WindUp did not start within {} s", START_TIMEOUT.as_secs());
        }
        std::thread::sleep(POLL);
    }
}

/// `windup.exe`, next to the editor.
fn program() -> anyhow::Result<PathBuf> {
    let program = std::env::current_exe()?.with_file_name("windup.exe");
    ensure!(
        program.is_file(),
        "{} is missing: install WindUp again, or build it with `cargo build`",
        program.display()
    );
    Ok(program)
}

fn log_path() -> anyhow::Result<PathBuf> {
    let folder = data_folder()?;
    std::fs::create_dir_all(&folder).with_context(|| format!("creating {}", folder.display()))?;
    Ok(folder.join("windup.log"))
}

/// `%LOCALAPPDATA%\windup`.
pub fn data_folder() -> anyhow::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(local).join("windup"))
}
