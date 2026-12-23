//! What a config shows on a monitor, drawn into pictures with made-up readings instead of on the
//! desktop. For the editor.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;

use crate::components::Component;
use crate::components::bar::Bar;
use crate::components::cards::Card;
use crate::components::clock::Clock;
use crate::components::notifications::Notifications;
use crate::components::widgets::SystemWidget;
use crate::config::load::Loaded;
use crate::config::{Config, wallpaper_for};
use crate::model::{
    Access, AudioDevice, BluetoothDevice, BluetoothDeviceId, BluetoothDeviceKind, Connection,
    ConnectionKind, Disk, Event, Image, ImageId, ImageStore, KeyboardLayout, LockKeys,
    MediaSession, MediaSessionId, Memory, Monitor, Notification, NotificationId, Pin,
    PlaybackStatus, PowerSource, RadioState, State, Throughput, Timeline, Volume, WifiConnection,
    WorkspaceInfo,
};
use crate::platform::wallpaper;
use crate::render::dcomp::snapshot::Snapshot;
use crate::render::{Color, Rect, Screen};
use crate::sources;

const CLEAR: Color = Color::rgba(0, 0, 0, 0.0);

/// The readings the user can play with. The others are made up.
#[derive(Debug, Clone, PartialEq)]
pub struct Readings {
    /// Percents.
    pub cpu: u8,
    pub memory: u8,
    pub volume: u8,
    pub playing: bool,
    /// Whether a notification has just arrived.
    pub notification: bool,
}

/// One component, drawn alone on a transparent background.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// Where it is in the config: `bar`, `clock`, `notifications`, `widgets.0`, `cards.2`.
    pub id: String,
    /// The component, in the DIPs of the monitor, from its top left corner.
    pub frame: Rect,
    /// The blocks inside a card, by their place in it, as `frame`.
    pub blocks: Vec<(Vec<usize>, Rect)>,
    /// The picture, which also has room for the shadow.
    pub bounds: Rect,
    /// In pixels.
    pub size: (u32, u32),
    /// Red, green, blue, alpha, row by row, the colors not multiplied by the alpha.
    pub pixels: Vec<u8>,
}

/// Draws configs. Keeps what is slow to get: the icons and the pictures of the cards.
///
/// The thread must have joined COM.
pub struct Preview {
    canvas: Snapshot,
    images: ImageStore,
    folder: PathBuf,
    pins: Vec<Pin>,
    pictures: HashMap<String, ImageId>,
}

impl Preview {
    /// `folder` is that of the config: the pins are there, and relative paths start from it.
    pub fn new(folder: PathBuf) -> anyhow::Result<Self> {
        let images = ImageStore::default();
        Ok(Self {
            canvas: Snapshot::new(images.clone())?,
            pins: sources::pinned(&folder.join("pins.toml"), &images),
            images,
            folder,
            pictures: HashMap::new(),
        })
    }

    /// The fonts a config can name, sorted.
    pub fn fonts(&self) -> anyhow::Result<Vec<String>> {
        self.canvas.fonts()
    }

    /// Everything on `monitor`, the `number`th from the left, with `scale` pixels per DIP. The
    /// components at the back come first. One that cannot be drawn is left out, and logged.
    pub fn draw(
        &mut self,
        loaded: Loaded,
        number: usize,
        monitor: &Monitor,
        scale: f32,
        readings: &Readings,
    ) -> Vec<Picture> {
        let screen = Screen::of(monitor).bounds;
        let mut state = State::default();
        for event in events(&loaded.config, number, monitor, readings, &self.pins) {
            state.apply(&event);
        }
        let mut shown = self.components(loaded, number, monitor, screen);
        // A notification only shows when it arrives after its component has started.
        for (_, component) in &mut shown {
            component.update(&state);
        }
        if readings.notification {
            state.apply(&Event::Notification(Notification {
                id: NotificationId(1),
                app: "Mail".into(),
                title: "Dinner tonight?".into(),
                body: "Shall we meet at eight?".into(),
            }));
        }
        shown
            .into_iter()
            .filter_map(|(id, mut component)| {
                component.update(&state);
                self.picture(&id, &component, screen, scale)
                    .inspect_err(|e| log::error!("drawing {id}: {e:#}"))
                    .ok()
            })
            .collect()
    }

    /// The same components as `Desktop::show`, in the same order.
    fn components(
        &mut self,
        loaded: Loaded,
        number: usize,
        monitor: &Monitor,
        screen: Rect,
    ) -> Vec<(String, Component)> {
        let config = loaded.config;
        let mut built = Vec::new();
        if let Some(bar) = config.bar.as_ref().and_then(|bar| bar.on(number, monitor)) {
            let bar = Bar::component(bar.clone(), screen, monitor);
            built.push(("bar".to_owned(), Ok(bar)));
        }
        if let Some(clock) = config.clock
            && clock.monitors.include(number, monitor)
        {
            built.push(("clock".into(), Clock::component(clock, &self.canvas)));
        }
        if let Some(notifications) = config.notifications
            && notifications.monitors.include(number, monitor)
        {
            let component = Notifications::component(notifications, &self.canvas);
            built.push(("notifications".into(), component));
        }
        for (index, widget) in loaded.widgets.into_iter().zip(config.widgets) {
            if widget.monitors.include(number, monitor) {
                let component = SystemWidget::component(widget, index, &self.canvas);
                built.push((format!("widgets.{index}"), component));
            }
        }
        let (pictures, images, folder) = (&mut self.pictures, &self.images, &self.folder);
        let mut picture = |file: &str| load_picture(pictures, images, folder, file);
        for (index, card) in loaded.cards.into_iter().zip(config.cards) {
            if card.monitors.include(number, monitor) {
                let component = Card::component(card, index, &self.canvas, &mut picture);
                built.push((format!("cards.{index}"), component));
            }
        }
        built
            .into_iter()
            .filter_map(|(id, component)| {
                let component = component
                    .inspect_err(|e: &anyhow::Error| log::error!("{id}: {e:#}"))
                    .ok()?;
                Some((id, component))
            })
            .collect()
    }

    fn picture(
        &self,
        id: &str,
        component: &Component,
        screen: Rect,
        scale: f32,
    ) -> anyhow::Result<Picture> {
        let (bounds, frame) = (component.bounds(screen), component.frame(screen));
        let pixels = |length: f32| (length * scale).ceil().max(1.0) as u32;
        let size = (pixels(bounds.width), pixels(bounds.height));
        let drawn = self
            .canvas
            .pixels_at(&component.render(), size, scale, CLEAR)?;
        Ok(Picture {
            id: id.to_owned(),
            frame: frame.offset(-screen.x, -screen.y),
            blocks: component
                .blocks(screen)
                .into_iter()
                .map(|(path, rect)| (path, rect.offset(-screen.x, -screen.y)))
                .collect(),
            bounds: Rect {
                // The pixels are whole: the picture may be a little larger than the layer.
                width: size.0 as f32 / scale,
                height: size.1 as f32 / scale,
                ..bounds.offset(-screen.x, -screen.y)
            },
            size,
            pixels: drawn.into_iter().flat_map(straight).collect(),
        })
    }
}

/// The picture behind the windows of `monitor`: that of the config, or what Windows shows.
///
/// The thread must have joined COM.
pub fn wallpaper(
    config: &Config,
    folder: &Path,
    number: usize,
    monitor: &Monitor,
) -> Option<PathBuf> {
    wallpaper_for(&config.wallpapers, number, monitor)
        .map(|file| folder.join(file))
        .filter(|file| file.is_file())
        .or_else(|| wallpaper::current(monitor.bounds))
}

fn load_picture(
    pictures: &mut HashMap<String, ImageId>,
    images: &ImageStore,
    folder: &Path,
    file: &str,
) -> anyhow::Result<ImageId> {
    if let Some(&id) = pictures.get(file) {
        return Ok(id);
    }
    let path = folder.join(file);
    let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let id = images.add(Image {
        bytes: bytes.into(),
        format: String::new(),
    });
    pictures.insert(file.to_owned(), id);
    Ok(id)
}

/// From blue, green, red, alpha with the colors multiplied by the alpha, as Direct2D draws.
fn straight([b, g, r, a]: [u8; 4]) -> [u8; 4] {
    let color = |c: u8| match a {
        0 => 0,
        _ => ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8,
    };
    [color(r), color(g), color(b), a]
}

fn events(
    config: &Config,
    number: usize,
    monitor: &Monitor,
    readings: &Readings,
    pins: &[Pin],
) -> Vec<Event> {
    let total_mib = 32 * 1024;
    let mut events = vec![
        Event::Tick(sources::now()),
        Event::Notifications(Vec::new()),
        Event::Cpu(readings.cpu),
        Event::Memory(Memory {
            used_mib: total_mib * u64::from(readings.memory) / 100,
            total_mib,
        }),
        Event::Disks(vec![Disk {
            letter: 'C',
            free_mib: 420_000,
            total_mib: 950_000,
        }]),
        Event::Network(Throughput {
            received: 3_400_000,
            sent: 120_000,
        }),
        Event::NetworkConnection(Some(Connection {
            kind: ConnectionKind::WiFi,
            name: "Home".into(),
            access: Access::Internet,
        })),
        Event::Wifi(Some(WifiConnection {
            ssid: "Home".into(),
            signal: 80,
        })),
        Event::Volume(Volume {
            level: readings.volume,
            muted: false,
        }),
        Event::AudioDevice(Some(AudioDevice {
            id: "speakers".into(),
            name: "Speakers".into(),
        })),
        Event::BluetoothRadio(RadioState::On),
        Event::BluetoothDevice(BluetoothDevice {
            id: BluetoothDeviceId(1),
            address: 1,
            name: "Headphones".into(),
            kind: BluetoothDeviceKind::Audio,
            connected: true,
        }),
        Event::Battery(81),
        Event::PowerSource(PowerSource::Battery),
        Event::KeyboardLayout(KeyboardLayout {
            language: "en-US".into(),
            id: 0x0409_0409,
        }),
        Event::LockKeys(LockKeys::default()),
        Event::Pins(pins.to_vec()),
    ];
    if readings.playing {
        events.extend([
            Event::MediaSession(MediaSession {
                id: MediaSessionId(1),
                app: "Player".into(),
                title: "Slow Tide".into(),
                artist: "Low Harbor".into(),
                album: "Evenings".into(),
                status: PlaybackStatus::Playing,
                timeline: Some(Timeline {
                    position: Duration::from_secs(95),
                    length: Duration::from_secs(240),
                    // Now: the position moves on from there.
                    updated: std::time::SystemTime::now(),
                }),
                cover: None,
            }),
            Event::MediaCurrent(Some(MediaSessionId(1))),
        ]);
    }
    if let Some(workspaces) = &config.workspaces {
        let mut numbers: Vec<u32> = workspaces
            .rule
            .iter()
            .filter(|rule| rule.persistent && rule.monitor.include(number, monitor))
            .map(|rule| rule.workspace)
            .chain([1])
            .collect();
        numbers.sort_unstable();
        numbers.dedup();
        let all = numbers.into_iter().map(|number| WorkspaceInfo {
            monitor: monitor.name.clone(),
            number,
            shown: number == 1,
            focused: number == 1,
            urgent: false,
            windows: 0,
        });
        events.push(Event::Workspaces(all.collect()));
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;
    use crate::model::PixelRect;

    fn monitor(left: i32) -> Monitor {
        let bounds = PixelRect {
            left,
            top: 0,
            right: left + 1500,
            bottom: 900,
        };
        Monitor {
            name: "test".into(),
            bounds,
            work_area: bounds,
            // 1000 × 600 DIPs.
            dpi: 144,
            primary: true,
        }
    }

    const READINGS: Readings = Readings {
        cpu: 12,
        memory: 65,
        volume: 40,
        playing: true,
        notification: false,
    };

    fn draw(text: &str, readings: &Readings) -> Vec<Picture> {
        let mut preview = Preview {
            canvas: Snapshot::new(ImageStore::default()).unwrap(),
            images: ImageStore::default(),
            folder: PathBuf::new(),
            pins: Vec::new(),
            pictures: HashMap::new(),
        };
        // Not the leftmost monitor: places are from its own corner.
        preview.draw(parse(text), 2, &monitor(1500), 2.0, readings)
    }

    #[test]
    fn each_component_is_a_picture_named_after_its_place_in_the_file() {
        let pictures = draw(
            "[bar]\n[clock]\nmonitors = 1\n[[widgets]]\n[[cards]]\nwidth = 0\n\
             [[cards]]\nposition = \"bottom-right\"\nwidth = 100\nheight = 50\nmargin = 10\n\
             background = \"#ff0000\"\n",
            &READINGS,
        );
        let ids: Vec<&str> = pictures.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["bar", "widgets.0", "cards.1"]);
        let card = &pictures[2];
        let frame = card.frame;
        assert_eq!(
            (frame.x, frame.y, frame.width, frame.height),
            (890.0, 540.0, 100.0, 50.0)
        );
        // Two pixels per DIP, the margin at the edge included.
        assert_eq!(card.size, (200, 120));
        assert_eq!(card.pixels.len(), 200 * 120 * 4);
        let middle = (50 * 200 + 100) * 4;
        assert_eq!(card.pixels[middle..middle + 4], [255, 0, 0, 255]);
    }

    #[test]
    fn the_blocks_of_a_card_are_told_by_their_place() {
        let pictures = draw(
            "[[cards]]\nmargin = 10\npadding = 5\ngap = 2\nchildren = [\n\
             { width = 20, height = 20 },\n\
             { children = [{ width = 8, height = 8 }] },\n]\n",
            &READINGS,
        );
        let found: Vec<_> = pictures[0]
            .blocks
            .iter()
            .map(|(path, at)| (path.as_slice(), at.x, at.y, at.width))
            .collect();
        assert_eq!(
            found,
            [
                (&[0][..], 15.0, 15.0, 20.0),
                (&[1][..], 37.0, 21.0, 8.0),
                (&[1, 0][..], 37.0, 21.0, 8.0),
            ]
        );
    }

    #[test]
    fn the_clock_and_the_notifications_can_be_moved() {
        let place = |text: &str| {
            let frame = draw(text, &READINGS)[0].frame;
            (frame.x, frame.y)
        };
        for name in ["clock", "notifications"] {
            let at = format!("[{name}]\nposition = \"top-left\"\nmargin = 0\n");
            assert_eq!(place(&at), (0.0, 0.0));
            assert_eq!(place(&format!("{at}offset = [30, 40]\n")), (30.0, 40.0));
        }
    }

    #[test]
    fn the_fonts_of_windows_are_known() {
        let canvas = Snapshot::new(ImageStore::default()).unwrap();
        assert!(canvas.fonts().unwrap().contains(&"Segoe UI".to_owned()));
    }

    #[test]
    fn the_readings_change_the_picture() {
        let text = "[[widgets]]\nkind = \"cpu\"\n";
        let busy = Readings {
            cpu: 95,
            ..READINGS
        };
        assert_ne!(draw(text, &READINGS), draw(text, &busy));
    }

    #[test]
    fn a_notification_shows_only_when_asked_for() {
        let visible = |notification| {
            let readings = Readings {
                notification,
                ..READINGS
            };
            let pictures = draw("[notifications]\n", &readings);
            pictures[0].pixels.iter().any(|byte| *byte != 0)
        };
        assert!(!visible(false));
        assert!(visible(true));
    }

    #[test]
    fn colors_are_no_longer_multiplied_by_the_alpha() {
        assert_eq!(straight([0, 64, 128, 128]), [255, 128, 0, 128]);
        assert_eq!(straight([0, 0, 0, 0]), [0, 0, 0, 0]);
        assert_eq!(straight([1, 2, 3, 255]), [3, 2, 1, 255]);
    }
}
