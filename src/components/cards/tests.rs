use super::*;
use crate::config::{BlockConfig, load};
use crate::model::{Event, Image, ImageStore, LocalTime, MediaSession, MediaSessionId, Memory};
use crate::model::{PlaybackStatus, Volume};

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
