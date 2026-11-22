//! Total CPU usage, from the times the system spent idle and busy since the previous poll.

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Times {
    idle: u64,
    /// Includes the idle time.
    kernel: u64,
    user: u64,
}

#[derive(Default)]
pub struct CpuMeter {
    previous: Option<Times>,
}

impl CpuMeter {
    /// `None` on the first poll: a usage needs two readings.
    pub fn sample(&mut self) -> Option<u8> {
        let current = read()?;
        let usage = self.previous.map(|previous| usage(previous, current));
        self.previous = Some(current);
        usage
    }
}

fn read() -> Option<Times> {
    let (mut idle, mut kernel, mut user) = Default::default();
    if let Err(e) = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) } {
        log::warn!("GetSystemTimes: {e}");
        return None;
    }
    let ticks =
        |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    Some(Times {
        idle: ticks(idle),
        kernel: ticks(kernel),
        user: ticks(user),
    })
}

fn usage(previous: Times, current: Times) -> u8 {
    let idle = current.idle.saturating_sub(previous.idle);
    let total = (current.kernel + current.user).saturating_sub(previous.kernel + previous.user);
    if total == 0 {
        return 0;
    }
    let busy = total.saturating_sub(idle);
    ((busy * 100 + total / 2) / total).min(100) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_is_the_busy_share_of_elapsed_time() {
        let before = Times {
            idle: 100,
            kernel: 200,
            user: 50,
        };
        // 100 ticks elapsed: 75 idle (counted in kernel), 25 busy.
        let after = Times {
            idle: 175,
            kernel: 290,
            user: 60,
        };
        assert_eq!(usage(before, after), 25);
        assert_eq!(usage(after, after), 0);
    }
}
