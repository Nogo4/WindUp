//! Media players (Spotify, browsers...) through the WinRT media session manager, the one behind
//! the panel above the volume flyout.
//!
//! Everything runs on a thread of its own: reading a session means waiting for asynchronous
//! WinRT calls, which must not block the loop. Windows raises the change events on its thread
//! pool; they only tell this thread what to read again, as a `Command`.

mod matching;
mod players;

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

use crate::model::{ImageStore, MediaCommand, MediaSessionId};
use players::Players;

/// What changed in a session, and so has to be read again.
#[derive(Debug, Clone, Copy)]
pub enum Part {
    /// Title, artist, album and cover.
    Properties,
    Playback,
    Timeline,
}

pub enum Command {
    SessionsChanged,
    CurrentChanged,
    Changed(MediaSessionId, Part),
    Control(MediaCommand),
    Stop,
}

pub struct Media {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Media {
    pub fn start(images: ImageStore) -> anyhow::Result<Self> {
        let (commands, received) = mpsc::channel();
        let sender = commands.clone();
        let thread = std::thread::Builder::new()
            .name("media".into())
            .spawn(move || {
                // A failure here only costs the media events: log it and let WindUp run.
                if let Err(e) = run(&received, sender, images) {
                    log::error!("media: {e}");
                }
            })?;
        Ok(Self {
            commands,
            thread: Some(thread),
        })
    }

    pub fn control(&self, command: MediaCommand) {
        let _ = self.commands.send(Command::Control(command));
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(
    received: &Receiver<Command>,
    commands: Sender<Command>,
    images: ImageStore,
) -> windows::core::Result<()> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let result = follow(received, commands, images);
    unsafe { RoUninitialize() };
    result
}

fn follow(
    received: &Receiver<Command>,
    commands: Sender<Command>,
    images: ImageStore,
) -> windows::core::Result<()> {
    let mut players = Players::attach(images, commands)?;
    // Ends when Stop is received, or when every sender is gone.
    while let Ok(command) = received.recv() {
        let result = match command {
            Command::SessionsChanged => players.refresh_sessions(),
            Command::CurrentChanged => players.refresh_current(),
            Command::Changed(id, part) => players.update(id, part),
            Command::Control(command) => players.control(command),
            Command::Stop => break,
        };
        // A player closing while being read fails that read only.
        if let Err(e) = result {
            log::warn!("media sessions: {e}");
        }
    }
    Ok(())
}

/// WinRT durations count 100 ns ticks.
fn duration(ticks: i64) -> Duration {
    Duration::from_nanos(u64::try_from(ticks).unwrap_or(0) * 100)
}

/// WinRT dates count 100 ns ticks since 1601, like a `FILETIME`.
fn system_time(ticks: i64) -> SystemTime {
    const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
    let since_unix = ticks - UNIX_EPOCH_TICKS;
    if since_unix >= 0 {
        SystemTime::UNIX_EPOCH + duration(since_unix)
    } else {
        SystemTime::UNIX_EPOCH - duration(-since_unix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_winrt_ticks() {
        assert_eq!(duration(25_000_000), Duration::from_millis(2500));
        assert_eq!(duration(-1), Duration::ZERO);
        // 2024-01-01T00:00:00Z.
        assert_eq!(
            system_time(133_485_408_000_000_000),
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_704_067_200)
        );
    }
}
