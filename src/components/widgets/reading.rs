//! What each widget kind reads from the state, and how wide its values can get.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::config::{MONTHS, Sample, Units, WEEKDAYS, WidgetConfig, WidgetKind, default_label};
use crate::model::{Access, ConnectionKind, PlaybackStatus, PowerSource, RadioState, State, Topic};

/// What the reading needs from the widget's config.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub kind: WidgetKind,
    pub decimals: usize,
    pub max_length: usize,
    pub drive: char,
    pub units: Units,
    pub max_rate: f32,
    pub labels: BTreeMap<String, String>,
}

impl Options {
    pub fn new(config: &WidgetConfig) -> Self {
        Self {
            kind: config.kind,
            decimals: config.decimals.into(),
            max_length: config.max_length,
            drive: config.drive,
            units: config.units,
            max_rate: config.max_rate,
            labels: config.labels.clone(),
        }
    }

    fn label(&self, word: &str) -> String {
        self.labels
            .get(word)
            .cloned()
            .unwrap_or_else(|| default_label(word).to_string())
    }

    /// A name cut to `max_length` characters, `…` included.
    fn name(&self, text: &str) -> String {
        if text.chars().count() <= self.max_length {
            return text.to_string();
        }
        let mut cut: String = text
            .chars()
            .take(self.max_length.saturating_sub(1))
            .collect();
        cut.push('…');
        cut
    }

    fn gib(&self, mib: u64) -> String {
        format!("{:.*}", self.decimals, mib as f64 / 1024.0)
    }

    fn rate(&self, bytes_per_second: u64) -> String {
        let (mut value, step, units) = match self.units {
            Units::Bytes => (
                bytes_per_second as f64,
                1024.0,
                ["B/s", "KB/s", "MB/s", "GB/s"],
            ),
            Units::Bits => (
                bytes_per_second as f64 * 8.0,
                1000.0,
                ["b/s", "Kb/s", "Mb/s", "Gb/s"],
            ),
        };
        let mut unit = 0;
        while value >= step && unit < units.len() - 1 {
            value /= step;
            unit += 1;
        }
        // Whole bytes have no decimals to show.
        let decimals = if unit == 0 { 0 } else { self.decimals };
        format!("{value:.decimals$} {}", units[unit])
    }

    /// The values each placeholder can take that may be the widest: an `auto` width is
    /// measured with the widest of them.
    pub fn candidates(&self, sample: Sample) -> Vec<String> {
        let decimal = |digits: usize| {
            let mut text = "0".repeat(digits);
            if self.decimals > 0 {
                text.push('.');
                text.push_str(&"0".repeat(self.decimals));
            }
            text
        };
        match sample {
            Sample::Text(text) => vec![text.to_string()],
            Sample::Digits(digits) => each_digit(&"0".repeat(digits)),
            Sample::Decimal(digits) => each_digit(&decimal(digits)),
            Sample::Rate => {
                let units: &[&str] = match self.units {
                    Units::Bytes => &["B/s", "KB/s", "MB/s", "GB/s"],
                    Units::Bits => &["b/s", "Kb/s", "Mb/s", "Gb/s"],
                };
                // Up to 1023 (or 999) before the next unit.
                units
                    .iter()
                    .flat_map(|unit| each_digit(&format!("{} {unit}", decimal(4))))
                    .collect()
            }
            Sample::Label(words) => words.iter().map(|w| self.label(w)).collect(),
            Sample::Name => vec!["0".repeat(self.max_length)],
        }
    }
}

/// `zeros` written with each digit in turn: in some fonts, Segoe UI Semibold among them, a 4 is
/// wider than a 0.
fn each_digit(zeros: &str) -> Vec<String> {
    ('0'..='9')
        .map(|digit| zeros.replace('0', &digit.to_string()))
        .collect()
}

/// One reading of what a widget shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// What the gauge and the levels follow, from 0 to 100.
    pub percent: f32,
    /// The value of each placeholder, already formatted.
    pub fields: Vec<(&'static str, String)>,
    /// The kind's states that hold, in the order of `WidgetKind::states`.
    pub states: Vec<&'static str>,
}

impl Reading {
    fn new(percent: f32, fields: Vec<(&'static str, String)>) -> Self {
        Self {
            percent,
            fields,
            states: Vec::new(),
        }
    }

    fn with(mut self, state: &'static str, holds: bool) -> Self {
        if holds {
            self.states.push(state);
        }
        self
    }
}

pub fn topics(kind: WidgetKind) -> &'static [Topic] {
    match kind {
        WidgetKind::Cpu | WidgetKind::Memory | WidgetKind::Disk => &[Topic::Resources],
        WidgetKind::Network | WidgetKind::Connection | WidgetKind::Wifi => &[Topic::Network],
        WidgetKind::Volume => &[Topic::Audio],
        WidgetKind::Bluetooth => &[Topic::Bluetooth],
        WidgetKind::Battery => &[Topic::Power],
        WidgetKind::Keyboard | WidgetKind::LockKeys => &[Topic::Keyboard],
        WidgetKind::Media => &[Topic::Media],
        WidgetKind::Time => &[Topic::Time],
    }
}

/// `None` when there is nothing to show: no reading yet, no battery, Wi-Fi adapter or player.
pub fn read(state: &State, o: &Options) -> Option<Reading> {
    let percent_of = |part: u64, total: u64| part as f32 * 100.0 / total.max(1) as f32;
    match o.kind {
        WidgetKind::Cpu => {
            let usage = state.cpu?;
            Some(Reading::new(
                usage.into(),
                vec![("usage", usage.to_string())],
            ))
        }
        WidgetKind::Memory => {
            let memory = state.memory?;
            let percent = percent_of(memory.used_mib, memory.total_mib);
            let free = memory.total_mib.saturating_sub(memory.used_mib);
            Some(Reading::new(
                percent,
                vec![
                    ("percent", format!("{percent:.0}")),
                    ("used", o.gib(memory.used_mib)),
                    ("total", o.gib(memory.total_mib)),
                    ("free", o.gib(free)),
                ],
            ))
        }
        WidgetKind::Disk => {
            let disk = state.disks.iter().find(|d| d.letter == o.drive)?;
            let used = disk.total_mib.saturating_sub(disk.free_mib);
            let percent = percent_of(used, disk.total_mib);
            Some(Reading::new(
                percent,
                vec![
                    ("letter", disk.letter.to_string()),
                    ("percent", format!("{percent:.0}")),
                    ("used", o.gib(used)),
                    ("total", o.gib(disk.total_mib)),
                    ("free", o.gib(disk.free_mib)),
                ],
            ))
        }
        WidgetKind::Network => {
            let throughput = state.throughput?;
            let per_unit = match o.units {
                Units::Bytes => 1024.0 * 1024.0,
                Units::Bits => 1_000_000.0 / 8.0,
            };
            let percent = throughput.received as f32 * 100.0 / (o.max_rate * per_unit);
            Some(Reading::new(
                percent.min(100.0),
                vec![
                    ("down", o.rate(throughput.received)),
                    ("up", o.rate(throughput.sent)),
                ],
            ))
        }
        WidgetKind::Connection => {
            let Some(connection) = state.connection.as_ref()? else {
                return Some(
                    Reading::new(
                        0.0,
                        vec![
                            ("name", String::new()),
                            ("type", String::new()),
                            ("access", String::new()),
                        ],
                    )
                    .with("disconnected", true),
                );
            };
            let kind = match connection.kind {
                ConnectionKind::Ethernet => "ethernet",
                ConnectionKind::WiFi => "wifi",
                ConnectionKind::Cellular => "cellular",
                ConnectionKind::Other => "other",
            };
            let access = match connection.access {
                Access::Internet => "internet",
                Access::Limited => "limited",
                Access::Local => "local",
            };
            Some(
                Reading::new(
                    if connection.access == Access::Internet {
                        100.0
                    } else {
                        0.0
                    },
                    vec![
                        ("name", o.name(&connection.name)),
                        ("type", o.label(kind)),
                        ("access", o.label(access)),
                    ],
                )
                .with("local", connection.access == Access::Local)
                .with("limited", connection.access == Access::Limited),
            )
        }
        WidgetKind::Wifi => match state.wifi.as_ref()? {
            Some(wifi) => Some(Reading::new(
                wifi.signal.into(),
                vec![
                    ("ssid", o.name(&wifi.ssid)),
                    ("signal", wifi.signal.to_string()),
                ],
            )),
            None => Some(
                Reading::new(0.0, vec![("ssid", String::new()), ("signal", "0".into())])
                    .with("disconnected", true),
            ),
        },
        WidgetKind::Volume => {
            let device = state.audio_device.as_ref();
            let no_device = matches!(device, Some(None));
            let volume = state.volume;
            if volume.is_none() && !no_device {
                return None;
            }
            let level = volume.map_or(0, |v| v.level);
            let name = device
                .and_then(Option::as_ref)
                .map_or("", |d| d.name.as_str());
            Some(
                Reading::new(
                    level.into(),
                    vec![("level", level.to_string()), ("device", o.name(name))],
                )
                .with("no-device", no_device)
                .with("muted", volume.is_some_and(|v| v.muted)),
            )
        }
        WidgetKind::Bluetooth => {
            let radio = state.bluetooth_radio?;
            // A device speaking both classic Bluetooth and Low Energy is listed twice, with
            // the same address: count it once.
            let mut connected: Vec<&crate::model::BluetoothDevice> = Vec::new();
            for device in state.bluetooth_devices.iter().filter(|d| d.connected) {
                if !connected.iter().any(|d| d.address == device.address) {
                    connected.push(device);
                }
            }
            let mut paired: Vec<u64> = state.bluetooth_devices.iter().map(|d| d.address).collect();
            paired.sort_unstable();
            paired.dedup();
            let names: Vec<&str> = connected.iter().map(|d| d.name.as_str()).collect();
            let word = match radio {
                RadioState::On => "on",
                RadioState::Off => "off",
                RadioState::Absent => "absent",
            };
            Some(
                Reading::new(
                    if radio == RadioState::On { 100.0 } else { 0.0 },
                    vec![
                        ("state", o.label(word)),
                        ("connected", connected.len().to_string()),
                        ("paired", paired.len().to_string()),
                        ("devices", o.name(&names.join(", "))),
                    ],
                )
                .with("absent", radio == RadioState::Absent)
                .with("off", radio == RadioState::Off)
                .with(
                    "connected",
                    radio == RadioState::On && !connected.is_empty(),
                ),
            )
        }
        WidgetKind::Battery => {
            let percent = state.battery?;
            let source = state.power_source;
            let word = match source {
                Some(PowerSource::Ac) => "ac",
                Some(PowerSource::Ups) => "ups",
                Some(PowerSource::Battery) | None => "battery",
            };
            Some(
                Reading::new(
                    percent.into(),
                    vec![("percent", percent.to_string()), ("source", o.label(word))],
                )
                .with("saver", state.battery_saver)
                .with("plugged", source.is_some_and(|s| s != PowerSource::Battery)),
            )
        }
        WidgetKind::Keyboard => {
            let layout = state.keyboard_layout.as_ref()?;
            let lang = layout
                .language
                .split('-')
                .next()
                .unwrap_or_default()
                .to_uppercase();
            Some(Reading::new(
                0.0,
                vec![("language", layout.language.clone()), ("lang", lang)],
            ))
        }
        WidgetKind::LockKeys => {
            let locks = state.lock_keys?;
            let word = |on: bool| o.label(if on { "on" } else { "off" });
            Some(
                Reading::new(
                    0.0,
                    vec![
                        ("caps", word(locks.caps)),
                        ("num", word(locks.num)),
                        ("scroll", word(locks.scroll)),
                    ],
                )
                .with("caps", locks.caps)
                .with("num", locks.num)
                .with("scroll", locks.scroll),
            )
        }
        WidgetKind::Time => {
            let time = state.time?;
            let word = |words: &[&'static str], index: usize| {
                words.get(index).map_or(String::new(), |w| o.label(w))
            };
            let seconds =
                u32::from(time.hour) * 3600 + u32::from(time.minute) * 60 + u32::from(time.second);
            let hour12 = match time.hour % 12 {
                0 => 12,
                hour => hour,
            };
            Some(Reading::new(
                // How much of the day is over.
                seconds as f32 * 100.0 / 86_400.0,
                vec![
                    ("hour", format!("{:02}", time.hour)),
                    ("hour12", hour12.to_string()),
                    ("period", o.label(if time.hour < 12 { "am" } else { "pm" })),
                    ("minute", format!("{:02}", time.minute)),
                    ("second", format!("{:02}", time.second)),
                    ("weekday", word(WEEKDAYS, time.weekday.into())),
                    ("day", time.day.to_string()),
                    ("month", format!("{:02}", time.month)),
                    // No month 0: it gives no name rather than the wrong one.
                    (
                        "month_name",
                        word(MONTHS, usize::from(time.month).wrapping_sub(1)),
                    ),
                    ("year", time.year.to_string()),
                ],
            ))
        }
        WidgetKind::Media => {
            let Some(session) = state.current_media() else {
                let empty =
                    ["title", "artist", "album", "app", "status"].map(|name| (name, String::new()));
                return Some(Reading::new(0.0, empty.into()).with("idle", true));
            };
            let status = match session.status {
                PlaybackStatus::Playing => "playing",
                PlaybackStatus::Paused => "paused",
                PlaybackStatus::Changing => "changing",
                PlaybackStatus::Stopped => "stopped",
            };
            // Where the track was at the last report: players only report now and then, so
            // the gauge moves in steps.
            let percent = session.timeline.map_or(0.0, |t| {
                let position = t.position_at(SystemTime::now(), PlaybackStatus::Paused);
                position.as_secs_f32() * 100.0 / t.length.as_secs_f32().max(1.0)
            });
            let app = session.app.trim_end_matches(".exe");
            Some(
                Reading::new(
                    percent,
                    vec![
                        ("title", o.name(&session.title)),
                        ("artist", o.name(&session.artist)),
                        ("album", o.name(&session.album)),
                        ("app", o.name(app)),
                        ("status", o.label(status)),
                    ],
                )
                .with("playing", session.status == PlaybackStatus::Playing)
                .with("paused", session.status == PlaybackStatus::Paused)
                .with("stopped", session.status == PlaybackStatus::Stopped),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AudioDevice, BluetoothDevice, BluetoothDeviceId, BluetoothDeviceKind, Connection, Disk,
        Event, KeyboardLayout, LockKeys, MediaSession, MediaSessionId, Throughput, Volume,
        WifiConnection,
    };

    #[test]
    fn the_widest_number_is_not_always_made_of_zeros() {
        let options = options(WidgetKind::Cpu);
        let candidates = options.candidates(Sample::Digits(3));
        assert!(candidates.contains(&"000".to_string()));
        assert!(candidates.contains(&"444".to_string()));
        let rates = options.candidates(Sample::Rate);
        assert!(rates.contains(&"4444.4 MB/s".to_string()), "{rates:?}");
    }

    #[test]
    fn the_time_has_a_date_and_a_twelve_hour_clock() {
        let at = |hour| {
            let time = crate::model::LocalTime {
                hour,
                minute: 5,
                second: 0,
                year: 2026,
                month: 12,
                day: 6,
                weekday: 0,
            };
            read(&state(&[Event::Tick(time)]), &options(WidgetKind::Time)).unwrap()
        };
        let noon = at(12);
        assert_eq!(
            (field(&noon, "hour12"), field(&noon, "period")),
            ("12", "pm")
        );
        assert_eq!(field(&at(0), "hour12"), "12");
        assert_eq!(field(&noon, "weekday"), "Sunday");
        assert_eq!(
            (field(&noon, "day"), field(&noon, "month_name")),
            ("6", "December")
        );
    }

    fn options(kind: WidgetKind) -> Options {
        Options::new(&WidgetConfig {
            kind,
            ..Default::default()
        })
    }

    fn state(events: &[Event]) -> State {
        let mut state = State::default();
        for event in events {
            state.apply(event);
        }
        state
    }

    fn field<'a>(reading: &'a Reading, name: &str) -> &'a str {
        &reading.fields.iter().find(|(n, _)| *n == name).unwrap().1
    }

    #[test]
    fn every_kind_gives_every_placeholder() {
        // The format is checked against `fields()`: a placeholder the reading forgot would
        // show as nothing.
        let full = state(&[
            Event::Cpu(1),
            Event::Memory(crate::model::Memory {
                used_mib: 1,
                total_mib: 2,
            }),
            Event::Disks(vec![Disk {
                letter: 'C',
                free_mib: 1,
                total_mib: 2,
            }]),
            Event::Network(Throughput::default()),
            Event::NetworkConnection(None),
            Event::Wifi(None),
            Event::Volume(Volume {
                level: 1,
                muted: false,
            }),
            Event::BluetoothRadio(RadioState::On),
            Event::Battery(50),
            Event::KeyboardLayout(KeyboardLayout {
                language: "fr-FR".into(),
                id: 0,
            }),
            Event::LockKeys(LockKeys::default()),
        ]);
        for kind in [
            WidgetKind::Cpu,
            WidgetKind::Memory,
            WidgetKind::Disk,
            WidgetKind::Network,
            WidgetKind::Connection,
            WidgetKind::Wifi,
            WidgetKind::Volume,
            WidgetKind::Bluetooth,
            WidgetKind::Battery,
            WidgetKind::Keyboard,
            WidgetKind::LockKeys,
            WidgetKind::Media,
        ] {
            let reading = read(&full, &options(kind)).unwrap_or_else(|| panic!("{kind:?}"));
            let mut given: Vec<_> = reading.fields.iter().map(|(n, _)| *n).collect();
            let mut expected: Vec<_> = kind.fields().iter().map(|(n, _)| *n).collect();
            given.sort_unstable();
            expected.sort_unstable();
            assert_eq!(given, expected, "{kind:?}");
            for state in &reading.states {
                assert!(kind.states().contains(state), "{kind:?} {state}");
            }
        }
    }

    #[test]
    fn disk_reads_the_configured_drive() {
        let s = state(&[Event::Disks(vec![
            Disk {
                letter: 'C',
                free_mib: 0,
                total_mib: 1024,
            },
            Disk {
                letter: 'D',
                free_mib: 3 * 1024,
                total_mib: 4 * 1024,
            },
        ])]);
        let mut o = options(WidgetKind::Disk);
        o.drive = 'D';
        let r = read(&s, &o).unwrap();
        assert_eq!(r.percent, 25.0);
        assert_eq!(field(&r, "free"), "3.0");
        o.drive = 'E';
        assert_eq!(read(&s, &o), None);
    }

    #[test]
    fn rates_pick_their_unit() {
        let mut o = options(WidgetKind::Network);
        assert_eq!(o.rate(500), "500 B/s");
        assert_eq!(o.rate(1536), "1.5 KB/s");
        assert_eq!(o.rate(3 * 1024 * 1024), "3.0 MB/s");
        o.units = Units::Bits;
        assert_eq!(o.rate(1_000_000), "8.0 Mb/s");
    }

    #[test]
    fn network_gauge_follows_the_download_against_max_rate() {
        let mut o = options(WidgetKind::Network);
        o.max_rate = 10.0;
        let s = state(&[Event::Network(Throughput {
            received: 5 * 1024 * 1024,
            sent: 0,
        })]);
        assert_eq!(read(&s, &o).unwrap().percent, 50.0);
    }

    #[test]
    fn connection_states_and_labels() {
        let mut o = options(WidgetKind::Connection);
        o.labels.insert("wifi".into(), "WLAN".into());
        let s = state(&[Event::NetworkConnection(Some(Connection {
            kind: ConnectionKind::WiFi,
            name: "Box".into(),
            access: Access::Limited,
        }))]);
        let r = read(&s, &o).unwrap();
        assert_eq!(field(&r, "type"), "WLAN");
        assert_eq!(r.states, ["limited"]);
        let off = read(&state(&[Event::NetworkConnection(None)]), &o).unwrap();
        assert_eq!(off.states, ["disconnected"]);
        assert_eq!(read(&State::default(), &o), None);
    }

    #[test]
    fn wifi_signal_is_the_percentage() {
        let s = state(&[Event::Wifi(Some(WifiConnection {
            ssid: "Box".into(),
            signal: 70,
        }))]);
        let r = read(&s, &options(WidgetKind::Wifi)).unwrap();
        assert_eq!((r.percent, field(&r, "ssid")), (70.0, "Box"));
    }

    #[test]
    fn names_are_cut_at_max_length() {
        let mut o = options(WidgetKind::Wifi);
        o.max_length = 4;
        assert_eq!(o.name("abcd"), "abcd");
        assert_eq!(o.name("abcdef"), "abc…");
    }

    #[test]
    fn volume_muted_and_without_device() {
        let o = options(WidgetKind::Volume);
        let muted = state(&[
            Event::AudioDevice(Some(AudioDevice {
                id: "1".into(),
                name: "Speakers".into(),
            })),
            Event::Volume(Volume {
                level: 30,
                muted: true,
            }),
        ]);
        let r = read(&muted, &o).unwrap();
        assert_eq!((r.percent, field(&r, "device")), (30.0, "Speakers"));
        assert_eq!(r.states, ["muted"]);
        let none = read(&state(&[Event::AudioDevice(None)]), &o).unwrap();
        assert_eq!(none.states, ["no-device"]);
    }

    #[test]
    fn bluetooth_counts_a_dual_mode_device_once() {
        let device = |id, address, connected| {
            Event::BluetoothDevice(BluetoothDevice {
                id: BluetoothDeviceId(id),
                address,
                name: "Buds".into(),
                kind: BluetoothDeviceKind::Audio,
                connected,
            })
        };
        let s = state(&[
            Event::BluetoothRadio(RadioState::On),
            device(1, 7, true),
            device(2, 7, true),
            device(3, 8, false),
        ]);
        let r = read(&s, &options(WidgetKind::Bluetooth)).unwrap();
        assert_eq!(field(&r, "connected"), "1");
        assert_eq!(field(&r, "paired"), "2");
        assert_eq!(field(&r, "devices"), "Buds");
        assert_eq!(r.states, ["connected"]);
    }

    #[test]
    fn battery_plugged_and_saver() {
        let s = state(&[
            Event::Battery(40),
            Event::PowerSource(PowerSource::Ac),
            Event::BatterySaver(true),
        ]);
        let r = read(&s, &options(WidgetKind::Battery)).unwrap();
        assert_eq!(field(&r, "source"), "plugged in");
        assert_eq!(r.states, ["saver", "plugged"]);
        // A desktop: Windows reports the power source, never a battery.
        let desktop = state(&[Event::PowerSource(PowerSource::Ac)]);
        assert_eq!(read(&desktop, &options(WidgetKind::Battery)), None);
    }

    #[test]
    fn keyboard_shows_the_language() {
        let s = state(&[Event::KeyboardLayout(KeyboardLayout {
            language: "fr-FR".into(),
            id: 0,
        })]);
        let r = read(&s, &options(WidgetKind::Keyboard)).unwrap();
        assert_eq!(field(&r, "lang"), "FR");
    }

    #[test]
    fn lock_keys_states() {
        let s = state(&[Event::LockKeys(LockKeys {
            caps: true,
            num: true,
            scroll: false,
        })]);
        let r = read(&s, &options(WidgetKind::LockKeys)).unwrap();
        assert_eq!(field(&r, "scroll"), "off");
        assert_eq!(r.states, ["caps", "num"]);
    }

    #[test]
    fn media_shows_the_current_player() {
        let o = options(WidgetKind::Media);
        assert_eq!(read(&State::default(), &o).unwrap().states, ["idle"]);
        let s = state(&[
            Event::MediaSession(MediaSession {
                id: MediaSessionId(1),
                app: "Spotify.exe".into(),
                title: "Song".into(),
                artist: "Band".into(),
                album: String::new(),
                status: PlaybackStatus::Paused,
                timeline: None,
                cover: None,
            }),
            Event::MediaCurrent(Some(MediaSessionId(1))),
        ]);
        let r = read(&s, &o).unwrap();
        assert_eq!(field(&r, "app"), "Spotify");
        assert_eq!(field(&r, "status"), "Paused");
        assert_eq!(r.states, ["paused"]);
    }
}
