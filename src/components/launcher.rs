//! The launcher: a search box over the installed applications, in a popup of its own.

use std::time::Duration;

use super::Action;
use super::popup::{Measure, MenuResponse};
use crate::config::LauncherConfig;
use crate::model::{App, MouseButton, search};
use crate::render::*;

/// How far it slides when it opens.
const SLIDE: f32 = 8.0;

/// Between an application's icon and its name.
const ICON_GAP: f32 = 12.0;

const CARET_WIDTH: f32 = 1.5;

/// Rows a notch of the wheel scrolls.
const WHEEL_ROWS: usize = 3;

pub struct Launcher {
    config: LauncherConfig,
    /// `None` until they are known.
    apps: Option<Vec<App>>,
    query: String,
    /// The end of the query, as much as the search box has room for, and its width.
    visible_query: (String, f32),
    /// The applications matching the query, best first: indices into `apps`.
    found: Vec<usize>,
    /// Into `found`.
    selected: usize,
    /// The first of `found` in sight.
    first: usize,
    /// How many are in sight at most.
    rows: usize,
    /// Where the pointer last was. Windows reports a move when the launcher opens under a
    /// pointer that stays still: only a real one selects.
    pointer: Option<(f32, f32)>,
}

impl Launcher {
    pub fn new(config: LauncherConfig, apps: Option<Vec<App>>, screen: Rect) -> Self {
        // No more rows than the screen has room for.
        let room = screen.height
            - config.top.resolve(screen.height)
            - config.input_height
            - 3.0 * config.padding;
        let rows = ((room / config.item_height).max(1.0) as usize).min(config.rows);
        let mut launcher = Self {
            config,
            apps: None,
            query: String::new(),
            visible_query: Default::default(),
            found: Vec::new(),
            selected: 0,
            first: 0,
            rows,
            pointer: None,
        };
        launcher.set_apps(apps);
        launcher
    }

    /// The list changed while it was open: the query stays, and so does the selection if it is
    /// still there.
    pub fn set_apps(&mut self, apps: Option<Vec<App>>) {
        let selected = self.selected_app().map(|app| app.id.clone());
        let first = self.first;
        self.apps = apps;
        self.search();
        let apps = self.apps.as_deref().unwrap_or_default();
        let again = self
            .found
            .iter()
            .position(|&i| selected.as_ref() == Some(&apps[i].id));
        if let Some(index) = again {
            self.first = first.min(self.found.len().saturating_sub(self.rows));
            self.select(index);
        }
    }

    fn selected_app(&self) -> Option<&App> {
        self.apps.as_ref()?.get(*self.found.get(self.selected)?)
    }

    fn search(&mut self) {
        self.found = search(self.apps.as_deref().unwrap_or_default(), &self.query);
        self.selected = 0;
        self.first = 0;
    }

    /// Its layer on the screen, and the largest its box gets in that layer. The layer does not
    /// follow the number of results: a surface that changes size flickers.
    pub fn place(&self, screen: Rect) -> (Rect, Rect) {
        let [top, right, bottom, left] = self.frame().reach();
        // The slide starts above the box.
        let top = top.max(SLIDE);
        let width = self.config.width.min(screen.width);
        let height = self.height(self.rows);
        let bounds = Rect {
            x: (screen.x + (screen.width - width) / 2.0 - left).round(),
            y: (screen.y + self.config.top.resolve(screen.height) - top).round(),
            width: left + width + right,
            height: top + height + bottom,
        };
        let area = Rect {
            x: left,
            y: top,
            width,
            height,
        };
        (bounds, area)
    }

    pub fn entrance(&self) -> Option<Animation> {
        let animation = &self.config.animation;
        (animation.duration > 0).then(|| Animation {
            property: AnimatedProperty::OffsetY,
            from: -SLIDE,
            to: 0.0,
            duration: Duration::from_millis(animation.duration),
            easing: animation.easing,
        })
    }

    fn frame(&self) -> Frame {
        Frame {
            background: Some(self.config.background),
            border: self.config.border,
            border_width: self.config.border_width,
            corners: self.config.radius,
            shadow: self.config.shadow,
        }
    }

    fn font(&self) -> TextStyle {
        TextStyle {
            family: self.config.font.family.clone(),
            size: self.config.font.size,
            weight: self.config.font.weight,
            align: TextAlign::Leading,
        }
    }

    fn height(&self, rows: usize) -> f32 {
        let c = &self.config;
        3.0 * c.padding + c.input_height + rows as f32 * c.item_height
    }

    /// The box as it is drawn: as tall as its results, or as the line saying there are none.
    pub fn shown(&self, area: Rect) -> Rect {
        Rect {
            height: self.height(self.found.len().clamp(1, self.rows)),
            ..area
        }
    }

    fn input_box(&self, area: Rect) -> Rect {
        let c = &self.config;
        Rect {
            x: area.x + c.padding + c.item_padding,
            y: area.y + c.padding,
            width: (area.width - 2.0 * (c.padding + c.item_padding)).max(0.0),
            height: c.input_height,
        }
    }

    /// The `index`th row in sight.
    fn row(&self, area: Rect, index: usize) -> Rect {
        let c = &self.config;
        Rect {
            x: area.x + c.padding,
            y: area.y + 2.0 * c.padding + c.input_height + index as f32 * c.item_height,
            width: (area.width - 2.0 * c.padding).max(0.0),
            height: c.item_height,
        }
    }

    /// The result under a point, as an index into `found`.
    fn at(&self, area: Rect, (x, y): (f32, f32)) -> Option<usize> {
        (0..self.rows.min(self.found.len() - self.first))
            .find(|&row| self.row(area, row).contains(x, y))
            .map(|row| self.first + row)
    }

    pub fn render(&self, area: Rect) -> Scene {
        let c = &self.config;
        let faint = c.foreground.with_alpha(c.foreground.a * 0.5);
        let mut scene = Scene::new().framed(self.shown(area), &self.frame());

        let input = self.input_box(area);
        let (query, width) = &self.visible_query;
        scene = if query.is_empty() {
            // Next to the caret rather than under it.
            let after = Rect {
                x: input.x + 4.0 * CARET_WIDTH,
                width: (input.width - 4.0 * CARET_WIDTH).max(0.0),
                ..input
            };
            scene.text(c.placeholder.clone(), after, self.font(), faint)
        } else {
            scene.text(query.clone(), input, self.font(), c.foreground)
        };
        let caret = (c.font.size * 1.3).round();
        scene = scene
            .rounded_rect(
                Rect {
                    x: input.x + width,
                    y: input.y + ((input.height - caret) / 2.0).round(),
                    width: CARET_WIDTH,
                    height: caret,
                },
                0.0,
                c.foreground,
            )
            .rounded_rect(
                Rect {
                    y: input.y + input.height + (c.padding / 2.0).floor(),
                    height: 1.0,
                    ..input
                },
                0.0,
                c.foreground.with_alpha(c.foreground.a * 0.1),
            );

        let inside = |row: Rect| Rect {
            x: row.x + c.item_padding,
            width: (row.width - 2.0 * c.item_padding).max(0.0),
            ..row
        };
        let Some(apps) = self.apps.as_ref().filter(|_| !self.found.is_empty()) else {
            let message = match self.apps {
                None => "Loading apps…",
                Some(_) => "No app found",
            };
            return scene.text(message, inside(self.row(area, 0)), self.font(), faint);
        };
        for (row, &index) in self.found[self.first..].iter().take(self.rows).enumerate() {
            let rect = self.row(area, row);
            if self.first + row == self.selected {
                scene = scene.rounded_rect(rect, c.item_radius, c.hover);
            }
            let app = &apps[index];
            let mut label = inside(rect);
            if c.icon_size > 0.0 {
                if let Some(icon) = app.icon {
                    let at = Rect {
                        x: label.x,
                        y: rect.y + ((rect.height - c.icon_size) / 2.0).round(),
                        width: c.icon_size,
                        height: c.icon_size,
                    };
                    scene = scene.image(icon, at);
                }
                label.x += c.icon_size + ICON_GAP;
                label.width = (label.width - c.icon_size - ICON_GAP).max(0.0);
            }
            scene = scene.text(app.name.clone(), label, self.font(), c.foreground);
        }
        scene
    }

    pub fn input(&mut self, input: LayerInput, area: Rect, measure: Measure) -> MenuResponse {
        let mut response = MenuResponse::default();
        let before = (self.selected, self.first);
        let at = (input.x, input.y);
        let last = self.found.len().saturating_sub(1);
        let mut chosen = None;
        match input.kind {
            InputKind::Char(c) => {
                self.query.push(c);
                self.query_changed(area, measure);
                response.redraw = true;
            }
            InputKind::Key(NavKey::Backspace) => {
                response.redraw = self.query.pop().is_some();
                self.query_changed(area, measure);
            }
            InputKind::Key(NavKey::DeleteWord) => {
                response.redraw = !self.query.is_empty();
                let kept = self.query.trim_end();
                let kept = kept.rfind(' ').map_or(0, |space| space + 1);
                self.query.truncate(kept);
                self.query_changed(area, measure);
            }
            InputKind::Key(NavKey::Up) => {
                // Past an end, back from the other one.
                self.select(self.selected.checked_sub(1).unwrap_or(last));
            }
            InputKind::Key(NavKey::Down) => {
                self.select(if self.selected < last {
                    self.selected + 1
                } else {
                    0
                });
            }
            InputKind::Key(NavKey::PageUp) => {
                self.select(self.selected.saturating_sub(self.rows));
            }
            InputKind::Key(NavKey::PageDown) => {
                self.select((self.selected + self.rows).min(last));
            }
            InputKind::Key(NavKey::Enter) => chosen = self.found.get(self.selected),
            InputKind::Key(NavKey::Escape) | InputKind::Deactivated => response.close = true,
            InputKind::Move => {
                let moved = self.pointer.replace(at).is_some_and(|before| before != at);
                if moved && let Some(under) = self.at(area, at) {
                    self.selected = under;
                }
            }
            InputKind::Scroll(wheel) => {
                let lowest = self.found.len().saturating_sub(self.rows);
                self.first = match wheel {
                    Wheel::Up => self.first.saturating_sub(WHEEL_ROWS),
                    Wheel::Down => (self.first + WHEEL_ROWS).min(lowest),
                };
                // The selection stays in sight, under the pointer if it can.
                self.selected = self
                    .at(area, at)
                    .unwrap_or_else(|| self.selected.clamp(self.first, self.first + self.rows - 1))
                    .min(last);
            }
            InputKind::Release(MouseButton::Left) => {
                chosen = self.at(area, at).and_then(|i| self.found.get(i));
            }
            // Around the box, the layer only has its shadow: as good as elsewhere.
            InputKind::Press(_) => response.close = !self.shown(area).contains(input.x, input.y),
            _ => {}
        }
        if let (Some(&index), Some(apps)) = (chosen, &self.apps) {
            response.action = Some(Action::Launch(format!(
                r"shell:AppsFolder\{}",
                apps[index].id
            )));
            response.close = true;
        }
        response.redraw |= before != (self.selected, self.first);
        response
    }

    /// Selects a result, scrolling just enough to have it in sight.
    fn select(&mut self, index: usize) {
        self.selected = index;
        self.first = self
            .first
            .clamp((index + 1).saturating_sub(self.rows), index);
    }

    fn query_changed(&mut self, area: Rect, measure: Measure) {
        let room = self.input_box(area).width - CARET_WIDTH;
        let font = self.font();
        let mut text = self.query.as_str();
        let mut width = measure(text, &font);
        while width > room && !text.is_empty() {
            let mut chars = text.chars();
            chars.next();
            text = chars.as_str();
            width = measure(text, &font);
        }
        self.visible_query = (text.to_owned(), width);
        self.search();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 1000.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    /// Each character is 10 DIPs wide.
    fn measure(text: &str, _: &TextStyle) -> f32 {
        text.chars().count() as f32 * 10.0
    }

    fn apps(names: &[&str]) -> Option<Vec<App>> {
        let app = |name: &&str| App {
            id: format!("id.{name}"),
            name: name.to_string(),
            icon: None,
        };
        Some(names.iter().map(app).collect())
    }

    /// Three rows at most.
    fn launcher(names: &[&str]) -> Launcher {
        let config = LauncherConfig {
            rows: 3,
            ..LauncherConfig::default()
        };
        Launcher::new(config, apps(names), SCREEN)
    }

    fn send(launcher: &mut Launcher, kind: InputKind, (x, y): (f32, f32)) -> MenuResponse {
        let (_, area) = launcher.place(SCREEN);
        launcher.input(LayerInput::at(kind, x, y), area, &measure)
    }

    fn key(launcher: &mut Launcher, key: NavKey) -> MenuResponse {
        send(launcher, InputKind::Key(key), (0.0, 0.0))
    }

    fn write(launcher: &mut Launcher, text: &str) {
        for c in text.chars() {
            assert!(send(launcher, InputKind::Char(c), (0.0, 0.0)).redraw);
        }
    }

    /// The middle of a row in sight.
    fn middle(launcher: &Launcher, row: usize) -> (f32, f32) {
        let (_, area) = launcher.place(SCREEN);
        let row = launcher.row(area, row);
        (row.x + row.width / 2.0, row.y + row.height / 2.0)
    }

    fn launch(name: &str) -> Option<Action> {
        Some(Action::Launch(format!(r"shell:AppsFolder\id.{name}")))
    }

    fn texts(launcher: &Launcher) -> Vec<String> {
        let (_, area) = launcher.place(SCREEN);
        let commands = launcher.render(area).into_commands();
        commands
            .into_iter()
            .filter_map(|command| match command {
                DrawCommand::Text { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn typing_then_enter_opens_the_best_match() {
        let mut launcher = launcher(&["Discord", "Spotify", "Steam"]);
        assert_eq!(
            texts(&launcher),
            ["Search apps", "Discord", "Spotify", "Steam"]
        );
        write(&mut launcher, "st");
        assert_eq!(texts(&launcher), ["st", "Steam"]);
        let response = key(&mut launcher, NavKey::Enter);
        assert_eq!(response.action, launch("Steam"));
        assert!(response.close);
    }

    #[test]
    fn space_is_typed_and_opens_nothing() {
        let mut launcher = launcher(&["Visual Studio Code"]);
        write(&mut launcher, "studio");
        // Windows sends the key, then the character.
        assert_eq!(key(&mut launcher, NavKey::Space), MenuResponse::default());
        write(&mut launcher, " code");
        assert_eq!(texts(&launcher), ["studio code", "Visual Studio Code"]);
    }

    #[test]
    fn erases_a_character_or_a_word() {
        let mut launcher = launcher(&["A"]);
        write(&mut launcher, "one two ");
        key(&mut launcher, NavKey::DeleteWord);
        assert_eq!(launcher.query, "one ");
        key(&mut launcher, NavKey::Backspace);
        assert_eq!(launcher.query, "one");
        key(&mut launcher, NavKey::DeleteWord);
        assert_eq!(launcher.query, "");
        assert!(!key(&mut launcher, NavKey::Backspace).redraw);
    }

    #[test]
    fn nothing_found_opens_nothing_and_does_not_break() {
        let mut launcher = launcher(&["A", "B"]);
        write(&mut launcher, "zzz");
        assert_eq!(texts(&launcher), ["zzz", "No app found"]);
        for k in [NavKey::Up, NavKey::Down, NavKey::PageUp, NavKey::PageDown] {
            key(&mut launcher, k);
        }
        send(&mut launcher, InputKind::Scroll(Wheel::Down), (0.0, 0.0));
        assert_eq!(key(&mut launcher, NavKey::Enter), MenuResponse::default());
    }

    #[test]
    fn the_list_can_arrive_after_the_first_letters() {
        let mut launcher = Launcher::new(LauncherConfig::default(), None, SCREEN);
        write(&mut launcher, "b");
        assert_eq!(texts(&launcher), ["b", "Loading apps…"]);
        launcher.set_apps(apps(&["A", "B"]));
        assert_eq!(texts(&launcher), ["b", "B"]);
    }

    #[test]
    fn a_new_list_keeps_the_selection() {
        let mut launcher = launcher(&["A", "B", "C", "D", "E"]);
        for _ in 0..3 {
            key(&mut launcher, NavKey::Down);
        }
        launcher.set_apps(apps(&["A", "B", "C", "D", "E"]));
        assert_eq!((launcher.selected, launcher.first), (3, 1));
        // One was installed before it.
        launcher.set_apps(apps(&["A", "AA", "B", "C", "D", "E"]));
        assert_eq!(key(&mut launcher, NavKey::Enter).action, launch("D"));
        // It is gone.
        launcher.set_apps(apps(&["A", "B"]));
        assert_eq!(key(&mut launcher, NavKey::Enter).action, launch("A"));
    }

    #[test]
    fn arrows_scroll_and_wrap_around() {
        let mut launcher = launcher(&["A", "B", "C", "D", "E"]);
        for _ in 0..3 {
            key(&mut launcher, NavKey::Down);
        }
        assert_eq!((launcher.selected, launcher.first), (3, 1));
        key(&mut launcher, NavKey::PageDown);
        assert_eq!((launcher.selected, launcher.first), (4, 2));
        key(&mut launcher, NavKey::Down);
        assert_eq!((launcher.selected, launcher.first), (0, 0));
        key(&mut launcher, NavKey::Up);
        assert_eq!(key(&mut launcher, NavKey::Enter).action, launch("E"));
    }

    #[test]
    fn a_still_pointer_does_not_take_the_selection() {
        let mut launcher = launcher(&["A", "B", "C", "D"]);
        let at = middle(&launcher, 2);
        assert!(!send(&mut launcher, InputKind::Move, at).redraw);
        assert_eq!(launcher.selected, 0);
        assert!(send(&mut launcher, InputKind::Move, (at.0 + 1.0, at.1)).redraw);
        assert_eq!(launcher.selected, 2);
    }

    #[test]
    fn a_click_opens_what_is_under_it_once_scrolled() {
        let mut launcher = launcher(&["A", "B", "C", "D"]);
        let at = middle(&launcher, 0);
        assert!(send(&mut launcher, InputKind::Scroll(Wheel::Down), at).redraw);
        let release = InputKind::Release(MouseButton::Left);
        assert_eq!(send(&mut launcher, release, at).action, launch("B"));
    }

    #[test]
    fn closes_on_escape_or_a_click_elsewhere() {
        let mut launcher = launcher(&["A"]);
        assert!(key(&mut launcher, NavKey::Escape).close);
        assert!(send(&mut launcher, InputKind::Deactivated, (0.0, 0.0)).close);
        let press = InputKind::Press(MouseButton::Left);
        let on = middle(&launcher, 0);
        assert!(!send(&mut launcher, press, on).close);
        // Where the third row would be with more results.
        let under = middle(&launcher, 2);
        assert!(send(&mut launcher, press, under).close);
    }

    #[test]
    fn is_centered_and_fits_the_screen() {
        let launcher = launcher(&["A"]);
        let (bounds, area) = launcher.place(SCREEN);
        assert_eq!(bounds.x + area.x + area.width / 2.0, 1500.0);
        assert_eq!(bounds.y + area.y, 220.0);
        let short = Rect {
            height: 300.0,
            ..SCREEN
        };
        let small = Launcher::new(LauncherConfig::default(), apps(&["A"]), short);
        let (bounds, area) = small.place(short);
        assert!(bounds.y + area.y + area.height <= short.height);
    }

    #[test]
    fn a_long_query_shows_its_end() {
        let mut launcher = launcher(&["A"]);
        write(&mut launcher, &"x".repeat(80));
        write(&mut launcher, "end");
        let (shown, width) = launcher.visible_query.clone();
        assert!(shown.ends_with("end") && shown.len() < 80);
        let (_, area) = launcher.place(SCREEN);
        assert!(width < launcher.input_box(area).width);
    }

    /// Draws the launcher of a config with the applications of this machine:
    /// `WINDUP_CONFIG=windup.toml WINDUP_SNAPSHOT=out.bmp cargo test launcher_snapshot -- --ignored`
    #[test]
    #[ignore]
    fn launcher_snapshot() {
        use crate::model::{Event, ImageStore, Topic};
        use crate::render::dcomp::snapshot::Snapshot;
        use crate::sources::{Sources, SwallowedShortcuts};
        use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG};

        let path = std::path::PathBuf::from(std::env::var("WINDUP_CONFIG").unwrap());
        let loaded = crate::config::load(&path).unwrap().unwrap();
        assert!(loaded.errors.is_empty(), "{:#?}", loaded.errors);
        let images = ImageStore::default();
        let start = std::time::Instant::now();
        let topics = [Topic::Apps].into();
        let shortcuts = SwallowedShortcuts::default();
        let sources = Sources::start(&topics, shortcuts, images.clone(), "unused".into()).unwrap();
        let mut found = None;
        while found.is_none() {
            let mut msg = MSG::default();
            unsafe { GetMessageW(&mut msg, None, 0, 0) }.unwrap();
            sources.translate(&msg, |event| {
                if let Event::Apps(apps) = event {
                    let icons = apps.iter().any(|app| app.icon.is_some());
                    println!("{} apps, icons: {icons}, {:?}", apps.len(), start.elapsed());
                    // The names come first.
                    found = icons.then_some(apps);
                }
            });
        }
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1707.0,
            height: 1067.0,
        };
        let canvas = Snapshot::new(images).unwrap();
        let mut launcher = Launcher::new(loaded.config.launcher.unwrap(), found, screen);
        let (bounds, area) = launcher.place(screen);
        let measure = |text: &str, style: &TextStyle| canvas.measure(text, style).unwrap().width;
        for c in std::env::var("WINDUP_QUERY").unwrap_or_default().chars() {
            launcher.input(LayerInput::at(InputKind::Char(c), 0.0, 0.0), area, &measure);
        }
        let size = (bounds.width as u32, bounds.height as u32);
        let out = std::env::var("WINDUP_SNAPSHOT").unwrap();
        let background = Color::rgba(0x60, 0x70, 0x90, 1.0);
        canvas
            .save(&launcher.render(area), size, background, out.as_ref())
            .unwrap();
    }
}
