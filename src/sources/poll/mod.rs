//! Values Windows does not announce, read again every second: keyboard layout, idle time, CPU,
//! memory, disks and network throughput. Each one is only reported when it changed.

mod cpu;
mod network;
mod system;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use anyhow::bail;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, MSG, SetTimer, WM_TIMER};

use super::queue;
use crate::model::{Disk, Event, KeyboardLayout, Memory, Throughput, Topic};
use cpu::CpuMeter;
use network::NetworkMeter;

const PERIOD_MS: u32 = 1000;
/// Free space moves slowly, and each drive costs a file system call.
const DISK_EVERY: u32 = 30;

pub const TOPICS: [Topic; 4] = [
    Topic::Keyboard,
    Topic::Session,
    Topic::Resources,
    Topic::Network,
];

pub struct Poller {
    timer: usize,
    polls: Cell<u32>,
    topics: HashSet<Topic>,
    readings: RefCell<Readings>,
}

#[derive(Default)]
struct Readings {
    layout: Changed<KeyboardLayout>,
    idle: Changed<u32>,
    cpu_meter: CpuMeter,
    cpu: Changed<u8>,
    memory: Changed<Memory>,
    disks: Changed<Vec<Disk>>,
    network_meter: NetworkMeter,
    network: Changed<Throughput>,
}

impl Poller {
    pub fn start(topics: &HashSet<Topic>) -> anyhow::Result<Self> {
        // A thread timer, like the clock's: WM_TIMER comes with a null hwnd and its id.
        let timer = unsafe { SetTimer(None, 0, PERIOD_MS, None) };
        if timer == 0 {
            bail!("SetTimer failed: {}", windows::core::Error::from_thread());
        }
        let poller = Self {
            timer,
            polls: Cell::new(0),
            topics: topics.clone(),
            readings: RefCell::default(),
        };
        // The first values right away rather than a second later.
        queue::push(poller.poll());
        Ok(poller)
    }

    pub fn translate(&self, msg: &MSG) -> Vec<Event> {
        if msg.message == WM_TIMER && msg.hwnd.is_invalid() && msg.wParam.0 == self.timer {
            self.poll()
        } else {
            Vec::new()
        }
    }

    fn poll(&self) -> Vec<Event> {
        let polls = self.polls.get();
        self.polls.set(polls.wrapping_add(1));
        let wants = |topic| self.topics.contains(&topic);
        let mut readings = self.readings.borrow_mut();
        let mut events = Vec::new();
        if wants(Topic::Keyboard) {
            let layout = system::keyboard_layout().and_then(|l| readings.layout.update(l));
            events.extend(layout.map(Event::KeyboardLayout));
        }
        if wants(Topic::Session) {
            let idle = system::idle_seconds().and_then(|s| readings.idle.update(s));
            events.extend(idle.map(Event::Idle));
        }
        if wants(Topic::Resources) {
            let cpu = readings
                .cpu_meter
                .sample()
                .and_then(|c| readings.cpu.update(c));
            events.extend(cpu.map(Event::Cpu));
            let memory = system::memory().and_then(|m| readings.memory.update(m));
            events.extend(memory.map(Event::Memory));
            if polls.is_multiple_of(DISK_EVERY) {
                let disks = readings.disks.update(system::disks());
                events.extend(disks.map(Event::Disks));
            }
        }
        if wants(Topic::Network) {
            let network = readings
                .network_meter
                .sample()
                .and_then(|n| readings.network.update(n));
            events.extend(network.map(Event::Network));
        }
        events
    }
}

impl Drop for Poller {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(None, self.timer);
        }
    }
}

/// The last reported value, to report only changes.
struct Changed<T>(Option<T>);

impl<T> Default for Changed<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: PartialEq + Clone> Changed<T> {
    fn update(&mut self, value: T) -> Option<T> {
        if self.0.as_ref() == Some(&value) {
            return None;
        }
        self.0 = Some(value.clone());
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_only_changes() {
        let mut idle = Changed::default();
        assert_eq!(idle.update(0), Some(0));
        assert_eq!(idle.update(0), None);
        assert_eq!(idle.update(1), Some(1));
    }
}
