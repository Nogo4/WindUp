//! Only one WindUp at a time. Two would fight over the same windows: each hides what it
//! believes belongs to a hidden workspace, sees the other's hides as applications hiding
//! their own windows and drops them, and only one of them gets a bound key (the first hook
//! swallows it). Two `cargo run` waiting on the same build lock start together that way.

use anyhow::bail;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

/// Held for the life of the process: Windows releases the mutex when the process ends, even
/// after a crash, so a dead WindUp never blocks the next one.
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    pub fn acquire() -> anyhow::Result<Self> {
        // `Local\`: one WindUp per session, each user has their own desktop.
        Self::named(&HSTRING::from("Local\\WindUp.SingleInstance"))
    }

    fn named(name: &HSTRING) -> anyhow::Result<Self> {
        let handle = unsafe { CreateMutexW(None, false, name) }?;
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let _ = unsafe { CloseHandle(handle) };
            bail!("WindUp is already running: stop it first");
        }
        Ok(Self(handle))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_instance_is_refused_until_the_first_is_gone() {
        // Its own name: a WindUp running on the machine must not make the test fail.
        let name = HSTRING::from(format!("Local\\WindUp.Test.{}", std::process::id()));
        let first = SingleInstance::named(&name).unwrap();
        assert!(SingleInstance::named(&name).is_err());
        drop(first);
        assert!(SingleInstance::named(&name).is_ok());
    }
}
