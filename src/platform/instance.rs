//! Only one WindUp at a time. Two would fight over the same windows: each hides what it
//! believes belongs to a hidden workspace, sees the other's hides as applications hiding
//! their own windows and drops them, and only one of them gets a bound key (the first hook
//! swallows it). Two `cargo run` waiting on the same build lock start together that way.
//!
//! The one running can be asked to stop from another process, by an event it waits for. Killing
//! it instead would leave the taskbar and the windows of other workspaces hidden.

use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError,
    HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, OpenMutexW,
    SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForSingleObject,
};
use windows::core::HSTRING;

// `Local\`: one WindUp per session, each user has their own desktop.
const NAME: &str = "Local\\WindUp.SingleInstance";
const POLL: Duration = Duration::from_millis(50);

/// Held for the life of the process: Windows releases the mutex when the process ends, even
/// after a crash, so a dead WindUp never blocks the next one.
pub struct SingleInstance {
    mutex: HANDLE,
    /// Set by `stop`. Left open until the process ends: `on_stop` waits for it on a thread.
    stop: HANDLE,
}

impl SingleInstance {
    pub fn acquire() -> anyhow::Result<Self> {
        Self::named(NAME)
    }

    fn named(name: &str) -> anyhow::Result<Self> {
        let mutex = unsafe { CreateMutexW(None, false, &HSTRING::from(name)) }?;
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let _ = unsafe { CloseHandle(mutex) };
            bail!("WindUp is already running: stop it first");
        }
        // Resets itself once waited for. Created with the mutex, so that a WindUp that is still
        // starting hears about it too.
        let stop = unsafe { CreateEventW(None, false, false, &stop_name(name)) }?;
        Ok(Self { mutex, stop })
    }

    /// Calls `then` once another process asks this one to stop.
    pub fn on_stop(&self, then: impl FnOnce() + Send + 'static) -> anyhow::Result<()> {
        // A handle is a number, valid on every thread.
        let stop = self.stop.0 as usize;
        std::thread::Builder::new()
            .name("stop".into())
            .spawn(move || {
                let stop = HANDLE(stop as *mut _);
                if unsafe { WaitForSingleObject(stop, INFINITE) } == WAIT_OBJECT_0 {
                    log::info!("asked to stop");
                    then();
                }
            })?;
        Ok(())
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.mutex) };
    }
}

pub fn is_running() -> bool {
    is_held(NAME)
}

/// Asks the WindUp that is running to stop, and waits until it has put everything back. Returns
/// whether there was one.
pub fn stop(timeout: Duration) -> anyhow::Result<bool> {
    stop_named(NAME, timeout)
}

fn is_held(name: &str) -> bool {
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) } {
        Ok(mutex) => {
            let _ = unsafe { CloseHandle(mutex) };
            true
        }
        // It is there, but runs as administrator.
        Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
    }
}

fn stop_named(name: &str, timeout: Duration) -> anyhow::Result<bool> {
    if !is_held(name) {
        return Ok(false);
    }
    let event = match unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &stop_name(name)) } {
        Ok(event) => event,
        // Gone in between, or a WindUp from before it could be asked.
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => {
            if !is_held(name) {
                return Ok(true);
            }
            bail!("this WindUp is an older version: stop it with Ctrl+C in its terminal");
        }
        Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => {
            bail!("WindUp runs as administrator: stop it with Ctrl+C in its terminal")
        }
        Err(e) => return Err(e).context("OpenEventW"),
    };
    let asked = unsafe { SetEvent(event) };
    let _ = unsafe { CloseHandle(event) };
    asked.context("SetEvent")?;
    let start = Instant::now();
    while is_held(name) {
        if start.elapsed() > timeout {
            bail!("WindUp did not stop within {} s", timeout.as_secs());
        }
        std::thread::sleep(POLL);
    }
    Ok(true)
}

fn stop_name(name: &str) -> HSTRING {
    HSTRING::from(format!("{name}.Stop"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Its own name: a WindUp running on the machine must not make the test fail, nor be stopped.
    fn name(test: &str) -> String {
        format!("Local\\WindUp.Test.{test}.{}", std::process::id())
    }

    #[test]
    fn a_second_instance_is_refused_until_the_first_is_gone() {
        let name = name("second");
        let first = SingleInstance::named(&name).unwrap();
        assert!(is_held(&name));
        assert!(SingleInstance::named(&name).is_err());
        drop(first);
        assert!(!is_held(&name));
        assert!(SingleInstance::named(&name).is_ok());
    }

    #[test]
    fn stops_the_one_running_and_waits_for_it() {
        let name = name("stop");
        assert!(!stop_named(&name, Duration::ZERO).unwrap(), "none running");
        let (asked, wait) = std::sync::mpsc::channel();
        let (ready, started) = std::sync::mpsc::channel();
        let running = std::thread::spawn({
            let name = name.clone();
            move || {
                let instance = SingleInstance::named(&name).unwrap();
                instance.on_stop(move || asked.send(()).unwrap()).unwrap();
                ready.send(()).unwrap();
                wait.recv().unwrap();
            }
        });
        started.recv().unwrap();
        assert!(stop_named(&name, Duration::from_secs(5)).unwrap());
        assert!(!is_held(&name));
        running.join().unwrap();
    }

    #[test]
    fn gives_up_on_one_that_does_not_stop() {
        let name = name("stuck");
        let _instance = SingleInstance::named(&name).unwrap();
        assert!(stop_named(&name, Duration::from_millis(100)).is_err());
    }
}
