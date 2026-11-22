//! Network throughput, from the byte counters of the physical interfaces.

use std::time::{Duration, Instant};

use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};

use crate::model::Throughput;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Counters {
    received: u64,
    sent: u64,
}

#[derive(Default)]
pub struct NetworkMeter {
    previous: Option<(Counters, Instant)>,
}

impl NetworkMeter {
    /// `None` on the first poll: a rate needs two readings.
    pub fn sample(&mut self) -> Option<Throughput> {
        let current = (read()?, Instant::now());
        let rate = self
            .previous
            .map(|(counters, at)| rate(counters, current.0, current.1 - at));
        self.previous = Some(current);
        rate
    }
}

/// The table lists each adapter several times: once as hardware, and once per filter driver
/// stacked on it (WFP, QoS...), all with the same counters. Only hardware interfaces that are
/// not filters are counted, which also leaves out loopback and VPN tunnels, whose traffic
/// already goes through a physical adapter.
fn read() -> Option<Counters> {
    const HARDWARE: u8 = 1 << 0;
    const FILTER: u8 = 1 << 1;
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let status = unsafe { GetIfTable2(&mut table) };
    if status.is_err() {
        log::warn!("GetIfTable2: {status:?}");
        return None;
    }
    // SAFETY: on success the table holds `NumEntries` rows, until FreeMibTable.
    let rows = unsafe {
        std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize)
    };
    let mut counters = Counters::default();
    for row in rows {
        let flags = row.InterfaceAndOperStatusFlags._bitfield;
        if flags & HARDWARE != 0 && flags & FILTER == 0 {
            counters.received += row.InOctets;
            counters.sent += row.OutOctets;
        }
    }
    unsafe { FreeMibTable(table as *const _) };
    Some(counters)
}

fn rate(previous: Counters, current: Counters, elapsed: Duration) -> Throughput {
    let seconds = elapsed.as_secs_f64();
    if seconds <= 0.0 {
        return Throughput::default();
    }
    // Counters go back to zero when an adapter is disabled or unplugged.
    let per_second = |before: u64, now: u64| (now.saturating_sub(before) as f64 / seconds) as u64;
    Throughput {
        received: per_second(previous.received, current.received),
        sent: per_second(previous.sent, current.sent),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_is_per_second_and_survives_counter_resets() {
        let before = Counters {
            received: 1000,
            sent: 500,
        };
        let after = Counters {
            received: 3000,
            sent: 100,
        };
        assert_eq!(
            rate(before, after, Duration::from_secs(2)),
            Throughput {
                received: 1000,
                sent: 0
            }
        );
    }
}
