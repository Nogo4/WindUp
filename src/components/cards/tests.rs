use super::*;
use crate::config::{BlockConfig, load};
use crate::model::{Event, Image, ImageStore, LocalTime, MediaSession, MediaSessionId, Memory};
use crate::model::{MediaCommand, PlaybackStatus, Volume, VolumeChange};
use crate::render::dcomp::snapshot::Snapshot;

/// Every character is 8 DIPs wide.
struct FixedWidth;

impl TextMeasurer for FixedWidth {
    fn measure(&self, text: &str, style: &TextStyle) -> anyhow::Result<Size> {
        Ok(Size {
            width: 8.0 * text.chars().count() as f32,
            height: style.size,
        })
    }
}

fn try_card(toml: &str) -> anyhow::Result<Component> {
    let loaded = load::parse(&format!("[[cards]]\nmargin = 0\n{toml}"));
    assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
    let config = loaded.config.cards.into_iter().next().unwrap();
    let images = ImageStore::default();
    Card::component(config, 0, &FixedWidth, &mut |path| {
        anyhow::ensure!(path == "a.png", "no file {path}");
        Ok(images.add(Image {
            bytes: [1].into(),
            format: String::new(),
        }))
    })
}

fn card(toml: &str) -> Component {
    try_card(toml).unwrap()
}

fn error(toml: &str) -> String {
    try_card(toml).err().expect("an error").to_string()
}

fn state(events: &[Event]) -> State {
    let mut state = State::default();
    for event in events {
        state.apply(event);
    }
    state
}

fn texts(component: &Component) -> Vec<(String, Rect, Paint)> {
    component
        .render()
        .commands()
        .iter()
        .filter_map(|c| match c {
            DrawCommand::Text {
                text, rect, paint, ..
            } => Some((text.clone(), *rect, *paint)),
            _ => None,
        })
        .collect()
}

fn shapes(component: &Component) -> Vec<(Rect, Paint)> {
    component
        .render()
        .commands()
        .iter()
        .filter_map(|c| match c {
            DrawCommand::RoundedRect { rect, paint, .. } => Some((*rect, *paint)),
            _ => None,
        })
        .collect()
}

fn places(component: &Component) -> Vec<(f32, f32, f32, f32)> {
    let rect = |r: Rect| (r.x, r.y, r.width, r.height);
    shapes(component).iter().map(|(r, _)| rect(*r)).collect()
}

const RED: Color = Color::rgba(0xff, 0, 0, 1.0);
const GREEN: Color = Color::rgba(0, 0xff, 0, 1.0);

#[test]
fn a_text_mixes_several_readings() {
    let mut c = card(r#"text = "{cpu.usage}% {time.hour}:{time.minute} {time.weekday}""#);
    let time = LocalTime {
        hour: 9,
        minute: 5,
        weekday: 1,
        ..Default::default()
    };
    assert!(c.update(&state(&[Event::Cpu(42), Event::Tick(time)])));
    assert_eq!(texts(&c)[0].0, "42% 09:05 Monday");
    assert!(c.subscriptions().contains(&Topic::Time));
    assert!(c.subscriptions().contains(&Topic::Resources));
}

#[test]
fn only_what_is_shown_causes_a_redraw() {
    let mut c = card(r#"text = "{time.minute}""#);
    let at = |second| {
        state(&[Event::Tick(LocalTime {
            second,
            ..Default::default()
        })])
    };
    assert!(c.update(&at(1)));
    assert!(!c.update(&at(2)));
}

#[test]
fn a_row_shares_the_free_room_between_the_blocks_that_fill() {
    let c = card(
        r##"
        width = 200
        height = 40
        padding = 10
        gap = 5
        background = "#000000"
        children = [
            { width = 20, height = 10, background = "#000000" },
            { width = "fill", height = "fill", background = "#000000" },
            { width = "fill", height = 10, background = "#000000" },
        ]"##,
    );
    assert_eq!(
        places(&c),
        [
            (0.0, 0.0, 200.0, 40.0),
            (10.0, 15.0, 20.0, 10.0),
            (35.0, 10.0, 75.0, 20.0),
            (115.0, 15.0, 75.0, 10.0),
        ]
    );
}

#[test]
fn a_column_is_as_large_as_its_blocks_need() {
    let c = card(
        r##"
        layout = "column"
        align = "end"
        gap = 4
        padding = { left = 6 }
        children = [
            { text = "four" },
            { width = 10, height = 10, background = "#000000" },
        ]"##,
    );
    assert_eq!((c.size().width, c.size().height), (38.0, 15.0 + 4.0 + 10.0));
    assert_eq!(places(&c), [(28.0, 19.0, 10.0, 10.0)]);
}

#[test]
fn justify_places_blocks_along_the_row() {
    let row = |justify: &str| {
        let c = card(&format!(
            r##"
            width = 100
            justify = "{justify}"
            children = [
                {{ width = 10, height = 10, background = "#000000" }},
                {{ width = 10, height = 10, background = "#000000" }},
            ]"##
        ));
        places(&c).iter().map(|p| p.0).collect::<Vec<_>>()
    };
    assert_eq!(row("start"), [0.0, 10.0]);
    assert_eq!(row("center"), [40.0, 50.0]);
    assert_eq!(row("end"), [80.0, 90.0]);
    assert_eq!(row("between"), [0.0, 90.0]);
}

#[test]
fn a_stack_centers_blocks_on_each_other() {
    let c = card(
        r##"
        layout = "stack"
        children = [
            { width = 60, height = 60, background = "#000000" },
            { width = 20, height = 10, background = "#000000" },
        ]"##,
    );
    assert_eq!(
        places(&c),
        [(0.0, 0.0, 60.0, 60.0), (20.0, 25.0, 20.0, 10.0)]
    );
}

#[test]
fn gauges_follow_a_reading_or_one_of_its_numbers() {
    let mut c = card(
        r##"
        children = [
            { gauge = "memory", width = 100, height = 8 },
            { gauge = "time.second", max = 60, width = 10, height = 80, vertical = true },
        ]"##,
    );
    let time = LocalTime {
        second: 15,
        ..Default::default()
    };
    let memory = Memory {
        used_mib: 50,
        total_mib: 200,
    };
    c.update(&state(&[Event::Tick(time), Event::Memory(memory)]));
    let places = places(&c);
    assert_eq!(places[1], (0.0, 36.0, 25.0, 8.0));
    // Upwards: a quarter of the height, at the bottom.
    assert_eq!(places[3], (100.0, 60.0, 10.0, 20.0));
}

#[test]
fn the_last_rule_that_holds_wins_and_boxes_color_their_texts() {
    let mut c = card(
        r##"
        when = [
            { value = "cpu", from = 50, foreground = "#00ff00" },
            { value = "cpu", from = 80, below = 90, foreground = "#ff0000" },
        ]
        children = [{ text = "{cpu.usage}" }]"##,
    );
    let mut color = |usage| {
        c.update(&state(&[Event::Cpu(usage)]));
        texts(&c)[0].2
    };
    assert_eq!(color(10), DEFAULT_FOREGROUND);
    assert_eq!(color(50), GREEN);
    assert_eq!(color(85), RED);
    assert_eq!(color(90), GREEN);
}

#[test]
fn a_state_changes_the_text_and_can_hide_a_block() {
    let mut c = card(
        r##"
        children = [
            { text = "{volume.level}", when = [{ is = "volume.muted", text = "muted" }] },
            { text = "x", when = [{ is = "volume.unavailable", visible = false }] },
        ]"##,
    );
    assert_eq!(texts(&c).len(), 1);
    // The widest text makes the room: "muted", then "x".
    assert_eq!(c.size().width, 40.0 + 8.0);
    let volume = |muted| state(&[Event::Volume(Volume { level: 30, muted })]);
    c.update(&volume(false));
    assert_eq!(texts(&c)[0].0, "30");
    assert_eq!(texts(&c).len(), 2);
    assert!(c.update(&volume(true)));
    assert_eq!(texts(&c)[0].0, "muted");
}

#[test]
fn hover_and_clicks_go_to_the_block_under_the_pointer() {
    let mut c = card(
        r##"
        on_click = "card"
        children = [
            { width = 20, height = 20, on_click = "first", background = "#00ff00",
              when = [{ is = "hover", background = "#ff0000" }] },
            { width = 20, height = 20 },
        ]"##,
    );
    assert!(c.interactive());
    let input = |kind, x| LayerInput::at(kind, x, 10.0);
    assert!(c.pointer(input(InputKind::Move, 5.0)).redraw);
    assert_eq!(shapes(&c)[0].1, RED);
    assert!(!c.pointer(input(InputKind::Move, 6.0)).redraw);
    assert!(c.pointer(input(InputKind::Move, 30.0)).redraw);
    assert_eq!(shapes(&c)[0].1, GREEN);
    let mut click = |x| {
        let release = InputKind::Release(MouseButton::Left);
        c.pointer(input(release, x)).action
    };
    assert_eq!(click(5.0), Some(Action::Launch("first".into())));
    assert_eq!(click(30.0), Some(Action::Launch("card".into())));
    assert_eq!(click(50.0), None);
    assert!(!card("text = \"a\"").interactive());
}

#[test]
fn buttons_control_the_player() {
    let mut c = card(
        r##"
        children = [
            { width = 20, height = 20, on_click = "media:previous" },
            { width = 20, height = 20, on_click = "media:next", on_scroll_up = "volume:+2" },
        ]"##,
    );
    // No reading, but the controls need their sources.
    assert!(c.subscriptions().contains(&Topic::Media));
    assert!(c.subscriptions().contains(&Topic::Audio));
    let mut at = |kind, x| c.pointer(LayerInput::at(kind, x, 10.0)).action;
    let release = InputKind::Release(MouseButton::Left);
    let media = |command| Some(Action::Control(Control::Media(command)));
    assert_eq!(at(release, 5.0), media(MediaCommand::Previous));
    assert_eq!(at(release, 25.0), media(MediaCommand::Next));
    let scroll = InputKind::Scroll(Wheel::Up);
    let louder = Control::Volume(VolumeChange::By(2));
    assert_eq!(at(scroll, 25.0), Some(Action::Control(louder)));
    assert_eq!(at(scroll, 5.0), None);
}

#[test]
fn a_gauge_is_dragged_without_clicking_the_box_around_it() {
    let mut c = card(
        r##"
        on_click = "card"
        padding = 10
        children = [
            { gauge = "volume", drag = true, width = 100, height = 4 },
            { width = 20, height = 20, on_click = "volume:mute" },
        ]"##,
    );
    let set = |level| Some(Action::Control(Control::Volume(VolumeChange::Set(level))));
    let press = InputKind::Press(MouseButton::Left);
    let release = InputKind::Release(MouseButton::Left);
    // The gauge is 100 wide from 10, in the middle of a row 20 high.
    let start = c.pointer(LayerInput::at(press, 60.0, 16.0));
    assert_eq!((start.action, start.redraw), (set(50), true));
    assert_eq!(places(&c)[1].2, 50.0);
    let moved = c.pointer(LayerInput::at(InputKind::Move, 300.0, 0.0));
    assert_eq!(moved.action, set(100));
    assert_eq!(c.pointer(LayerInput::at(release, 60.0, 16.0)).action, None);
    // Within reach of the gauge, but on the button.
    assert_eq!(c.pointer(LayerInput::at(press, 111.0, 20.0)).action, None);
    let muted = Action::Control(Control::Volume(VolumeChange::ToggleMute));
    assert_eq!(
        c.pointer(LayerInput::at(release, 111.0, 20.0)).action,
        Some(muted)
    );
}

#[test]
fn a_hidden_card_lets_clicks_through() {
    let mut c = card(
        r##"
        text = "x"
        on_click = "media:next"
        when = [{ is = "volume.muted", visible = false }]"##,
    );
    let volume = |muted| state(&[Event::Volume(Volume { level: 30, muted })]);
    c.update(&volume(false));
    assert!(c.interactive());
    c.update(&volume(true));
    assert!(!c.interactive());
}

#[test]
fn only_volume_and_media_gauges_can_be_dragged() {
    assert!(error("gauge = \"cpu\"\ndrag = true").contains("drag"));
    assert!(error("text = \"a\"\ndrag = true").contains("gauge"));
    assert!(try_card("gauge = \"media\"\ndrag = true").is_ok());
}

#[test]
fn the_cover_follows_the_player() {
    let mut c = card(r#"image = "media.cover""#);
    let images = ImageStore::default();
    let cover = images.add(Image {
        bytes: [1].into(),
        format: String::new(),
    });
    let playing = state(&[
        Event::MediaSession(MediaSession {
            id: MediaSessionId(1),
            app: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            status: PlaybackStatus::Playing,
            timeline: None,
            cover: Some(cover),
        }),
        Event::MediaCurrent(Some(MediaSessionId(1))),
    ]);
    assert_eq!(c.subscriptions(), [Topic::Media]);
    assert!(c.render().commands().is_empty());
    assert!(c.update(&playing));
    assert!(matches!(
        c.render().commands(),
        [DrawCommand::Image { id, .. }] if *id == cover
    ));
}

#[test]
fn the_layer_has_room_for_the_shadows_that_stick_out() {
    let c = card(
        r##"
        padding = 10
        children = [{ width = 20, height = 20, shadow = { blur = 10, y = 4 } }]"##,
    );
    // The blur reaches 15 around the block, 4 further down, of which 10 are in the padding.
    assert_eq!(
        c.outset,
        Sides {
            top: 1.0,
            bottom: 9.0,
            left: 5.0,
            right: 5.0
        }
    );
}

#[test]
fn mistakes_say_where_they_are_and_what_is_expected() {
    for (toml, expected) in [
        ("text = \"{gpu.usage}\"", "gpu"),
        ("text = \"{cpu.temp}\"", "usage"),
        ("text = \"{cpu}\"", "usage"),
        ("gauge = \"media.title\"", "not a number"),
        ("text = \"a\"\nring = \"cpu\"", "one thing"),
        ("width = \"fill\"", "fill"),
        ("image = \"b.png\"", "no file b.png"),
        ("align = \"between\"", "justify"),
        ("children = [{}, { text = \"{cpu.x}\" }]", "block 2"),
        ("when = [{ is = \"volume.loud\" }]", "muted"),
        ("when = [{ visible = false }]", "needs `is` or `value`"),
        ("when = [{ value = \"cpu\" }]", "`from`"),
        ("when = [{ is = \"hover\", from = 3 }]", "`value`"),
        ("when = [{ is = \"hover\", text = \"a\" }]", "text"),
        ("labels = { monday = \"lundi\" }", "monday"),
    ] {
        let error = error(toml);
        assert!(error.contains(expected), "{toml}: {error}");
        assert!(error.starts_with("card 1"), "{error}");
    }
}

#[test]
fn a_disk_is_chosen_by_its_letter() {
    let mut c = card(r#"text = "{disk.d.letter} {disk.letter}""#);
    let disk = |letter| crate::model::Disk {
        letter,
        free_mib: 1,
        total_mib: 2,
    };
    c.update(&state(&[Event::Disks(vec![disk('C'), disk('D')])]));
    assert_eq!(texts(&c)[0].0, "D C");
}

#[test]
fn a_card_passes_every_block_key_on() {
    let config = CardConfig {
        gap: 3.0,
        vertical: true,
        text: Some("a".into()),
        ..Default::default()
    };
    let expected = BlockConfig {
        gap: 3.0,
        vertical: true,
        text: Some("a".into()),
        ..Default::default()
    };
    assert_eq!(config.block(), expected);
}

/// Draws what a config shows with made-up readings, to look at it. Run by hand:
/// `WINDUP_CONFIG=windup.toml WINDUP_SNAPSHOT=out.bmp cargo test snapshot -- --ignored`
#[test]
#[ignore]
fn snapshot() {
    use crate::components::widgets::SystemWidget;
    use crate::components::{bar::Bar, clock::Clock, notifications::Notifications};
    use crate::model::*;

    let path = std::path::PathBuf::from(std::env::var("WINDUP_CONFIG").unwrap());
    let loaded = load::load(&path).unwrap().unwrap();
    assert!(loaded.errors.is_empty(), "{:#?}", loaded.errors);
    let config = loaded.config;
    let images = ImageStore::default();
    let canvas = Snapshot::new(images.clone()).unwrap();
    let (width, height) = (1707, 1067);

    let cover = std::env::var("WINDUP_COVER").ok().map(|cover| {
        images.add(Image {
            bytes: std::fs::read(cover).unwrap().into(),
            format: String::new(),
        })
    });
    let app = |name: &str| AppId {
        aumid: Some(name.into()),
        ..Default::default()
    };
    let names = ["Explorer", "Discord", "Chrome", "Spotify", "Code"];
    let session = MediaSession {
        id: MediaSessionId(1),
        app: "Spotify.exe".into(),
        title: "Midnight City".into(),
        artist: "M83".into(),
        album: String::new(),
        status: PlaybackStatus::Playing,
        timeline: Some(Timeline {
            position: Duration::from_secs(100),
            length: Duration::from_secs(240),
            updated: std::time::SystemTime::UNIX_EPOCH,
        }),
        cover,
    };
    let number =
        |name: &str, default| std::env::var(name).map_or(default, |value| value.parse().unwrap());
    let pixel = |name: &str| std::env::var(name).map_or(-1.0, |v| v.parse::<f32>().unwrap());
    let bounds = PixelRect {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    let monitor = Monitor {
        name: "1".into(),
        bounds,
        work_area: bounds,
        dpi: 96,
        primary: true,
    };
    let mut state = state(&[
        Event::Cpu(number("WINDUP_CPU", 72)),
        Event::Memory(Memory {
            used_mib: 19_000,
            total_mib: 32_000,
        }),
        Event::Disks(vec![Disk {
            letter: 'C',
            free_mib: 200_000,
            total_mib: 900_000,
        }]),
        Event::Volume(Volume {
            level: 45,
            muted: number("WINDUP_MUTED", 0) == 1,
        }),
        Event::NetworkConnection(Some(Connection {
            kind: ConnectionKind::Ethernet,
            name: "Réseau 2".into(),
            access: Access::Internet,
        })),
        Event::Network(Throughput {
            received: 3_400_000,
            sent: 120_000,
        }),
        Event::Tick(LocalTime {
            hour: 21,
            minute: 37,
            second: 48,
            year: 2026,
            month: 12,
            day: 22,
            weekday: 2,
        }),
        Event::MediaSession(session),
        Event::MediaCurrent(Some(MediaSessionId(1))),
        Event::Workspaces(
            (1..=4)
                .map(|number| WorkspaceInfo {
                    monitor: "1".into(),
                    number,
                    shown: number == 1,
                    focused: number == 1,
                    urgent: number == 3,
                    windows: 1,
                })
                .collect(),
        ),
        Event::Pins(
            names
                .map(|name| Pin {
                    name: name.into(),
                    launch: name.into(),
                    app: app(name),
                    icon: None,
                })
                .into(),
        ),
        Event::Tasks(vec![Task {
            window: WindowId(1),
            title: "Discord".into(),
            app: app("Discord"),
            app_name: "Discord".into(),
            icon: None,
            monitor: Some("1".into()),
        }]),
        Event::WindowFocused(WindowInfo {
            id: WindowId(1),
            title: "Discord".into(),
            class: String::new(),
        }),
        Event::Notifications(Vec::new()),
    ]);
    let toast = Event::Notifications(vec![Notification {
        id: NotificationId(1),
        app: "Discord".into(),
        title: "Léa".into(),
        body: "On se retrouve à 22 h ?".into(),
    }]);

    let screen = Rect {
        x: 0.0,
        y: 0.0,
        width: width as f32,
        height: height as f32,
    };
    let mut shown = Vec::new();
    if let Some(bar) = config.bar {
        shown.push(Bar::component(bar, screen, &monitor));
    }
    if let Some(clock) = config.clock {
        shown.push(Clock::component(clock, &canvas).unwrap());
    }
    if let Some(notifications) = config.notifications {
        shown.push(Notifications::component(notifications, &canvas).unwrap());
    }
    for (i, widget) in config.widgets.into_iter().enumerate() {
        shown.push(SystemWidget::component(widget, i, &canvas).unwrap());
    }
    let folder = path.parent().unwrap();
    for (i, card) in config.cards.into_iter().enumerate() {
        let mut picture = |file: &str| {
            Ok(images.add(Image {
                bytes: std::fs::read(folder.join(file))?.into(),
                format: String::new(),
            }))
        };
        shown.push(Card::component(card, i, &canvas, &mut picture).unwrap());
    }

    let mut scene = Scene::new();
    // Where the pointer rests, to see what `hover` does.
    let pointer = (pixel("WINDUP_X"), pixel("WINDUP_Y"));
    // A notification only shows when it arrives after the component has started.
    for component in &mut shown {
        component.update(&state);
    }
    state.apply(&toast);
    for mut component in shown {
        component.update(&state);
        let bounds = component.bounds(screen);
        if bounds.contains(pointer.0, pointer.1) {
            let (x, y) = (pointer.0 - bounds.x, pointer.1 - bounds.y);
            component.pointer(LayerInput::at(InputKind::Move, x, y));
        }
        for command in component.render().into_commands() {
            scene = scene.command(command.offset(bounds.x, bounds.y));
        }
    }
    let out = std::env::var("WINDUP_SNAPSHOT").unwrap();
    let background = Color::rgba(0x4a, 0x56, 0x78, 1.0);
    let size = (width as u32, height as u32);
    canvas.save(&scene, size, background, out.as_ref()).unwrap();
}
