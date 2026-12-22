mod app;
mod cli;
mod components;
mod config;
mod model;
mod platform;
mod render;
mod sources;

use std::path::Path;

use anyhow::Context;

use app::App;
use components::Action;
use components::bar::Bar;
use components::cards::Card;
use components::clock::Clock;
use components::notifications::Notifications;
use components::widgets::SystemWidget;
use config::{Bind, BindAction, Config};
use model::{Event, Image, ImageId, ImageStore, PixelRect, Shortcut, Target, Topic};
use platform::appbar::AppBar;
use platform::taskbar::Taskbar;
use platform::workspaces::WorkspaceManager;
use platform::{display, message_loop};
use render::Rect;
use render::dcomp::DCompBackend;
use sources::{Sources, SwallowedShortcuts};

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args = cli::parse(std::env::args().skip(1))?;
    // Before touching any window or the taskbar.
    let _instance = platform::instance::SingleInstance::acquire()?;
    let path = match args.config {
        Some(path) => path,
        None => config::default_path()?,
    };
    let mut config = match config::load(&path)? {
        Some(loaded) => {
            log::info!("config: {}", path.display());
            for error in &loaded.errors {
                log::error!("{}: {error}", path.display());
            }
            loaded.config
        }
        None => {
            log::warn!("no config at {}: nothing to show", path.display());
            Config::default()
        }
    };

    display::init_dpi_awareness();
    let scale = display::system_scale();
    let screen = display::primary_screen(scale);

    let images = ImageStore::default();
    let mut app = App::new(Box::new(DCompBackend::new(scale, images.clone())?));
    // Dropped when `main` returns, like the taskbar: the room is given back.
    let mut app_bars = Vec::new();
    // Bars that go away when a window covers them need to know where the windows are.
    let watch_areas = config
        .bar
        .as_ref()
        .is_some_and(|bar| bar.autohide.mode == config::HideMode::Overlap);
    let mut areas = Vec::new();
    if let Some(bar) = config.bar {
        for monitor in bar_monitors(&bar.monitors) {
            let area = Rect {
                x: monitor.bounds.left as f32 / scale,
                y: monitor.bounds.top as f32 / scale,
                width: (monitor.bounds.right - monitor.bounds.left) as f32 / scale,
                height: (monitor.bounds.bottom - monitor.bounds.top) as f32 / scale,
            };
            app.mount(Bar::component(bar.clone(), area, &monitor), area)?;
            if bar.reserve && bar.autohide.mode != config::HideMode::Never {
                log::warn!("bar: `reserve` is ignored with `autohide`");
            } else if bar.reserve {
                let thickness = (bar.reserved() * scale).round() as i32;
                // Without it the bar still shows, over the windows.
                match AppBar::reserve(monitor.bounds, bar.edge, thickness) {
                    Ok(app_bar) => app_bars.push(app_bar),
                    Err(e) => log::error!("reserving room for the bar: {e:#}"),
                }
            }
        }
    }
    if let Some(clock) = config.clock {
        let clock = Clock::component(clock, app.backend())?;
        app.mount(clock, screen)?;
    }
    if let Some(notifications) = config.notifications {
        let notifications = Notifications::component(notifications, app.backend())?;
        app.mount(notifications, screen)?;
    }

    for (index, widget) in std::mem::take(&mut config.widgets).into_iter().enumerate() {
        // A mistake in one widget (a bad placeholder, a font that fails) leaves the others.
        match SystemWidget::component(widget, index, app.backend()) {
            Ok(widget) => app.mount(widget, screen)?,
            Err(e) => log::error!("{e:#}"),
        }
    }

    // Relative paths start from the config's folder, where the pictures of a theme are.
    let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut picture = |file: &str| load_picture(&folder.join(file), &images);
    for (index, card) in std::mem::take(&mut config.cards).into_iter().enumerate() {
        // As with widgets, a mistake in one card leaves the others.
        match Card::component(card, index, app.backend(), &mut picture) {
            Ok(card) => app.mount(card, screen)?,
            Err(e) => log::error!("{e:#}"),
        }
    }

    let mut topics = app.topics();
    // Dropped when `main` returns, which shows the taskbar again whatever the way out (Ctrl+C,
    // error, panic).
    let taskbar = config
        .hide
        .as_ref()
        .is_some_and(|hide| hide.taskbar)
        .then(Taskbar::hide);
    if taskbar.is_some() || !app_bars.is_empty() {
        // Windows: the taskbar being shown again; Session: Explorer restarting.
        topics.extend([Topic::Windows, Topic::Session]);
    }
    if args.watch_events {
        topics.extend(Topic::ALL);
    }
    let shortcuts = SwallowedShortcuts {
        disabled: config.shortcuts.map(|s| s.disable).unwrap_or_default(),
        bound: config.binds.iter().map(|bind| bind.keys).collect(),
    };
    for shortcut in &shortcuts.disabled {
        log::info!("shortcut disabled: {shortcut}");
    }
    for bind in &config.binds {
        log::info!("bind: {} → {:?}", bind.keys, bind.actions);
    }
    if !config.binds.is_empty() {
        // `Event::Shortcut` comes under this topic.
        topics.insert(Topic::Keyboard);
    }
    // Dropped when `main` returns, like the taskbar: every hidden window is shown again.
    let mut workspaces = config.workspaces.take().map(WorkspaceManager::start);
    if let Some(workspaces) = &mut workspaces {
        // Workspaces: the end of a slide comes back through the queue.
        topics.extend([Topic::Windows, Topic::Displays, Topic::Workspaces]);
        app.handle(
            workspaces
                .changed_info()
                .unwrap_or(Event::Workspaces(Vec::new())),
        );
    }
    // The pins are kept next to the config: they are the user's, like the config.
    let pins = path.with_file_name("pins.toml");
    let sources = Sources::start(&topics, shortcuts, images, pins)?;

    if watch_areas {
        send_window_areas(&mut areas, &mut app);
    }

    log::info!("WindUp started, Ctrl+C to quit");
    message_loop::run(|msg| {
        sources.translate(msg, |event| {
            // Ticks and mouse moves would bury everything else. `App::handle` still logs them
            // at debug level.
            if args.watch_events && !matches!(event, Event::Tick(_) | Event::MouseMoved(_)) {
                // Hundreds of applications would fill the screen on one line.
                if let Event::Apps(apps) = &event {
                    log::info!("Apps: {} applications", apps.len());
                    for app in apps {
                        log::info!("  {app:?}");
                    }
                } else {
                    log::info!("{event:?}");
                }
                if let Event::MediaSession(session) = &event
                    && let Some(cover) = session.cover
                {
                    log::info!("  {cover:?}: {:?}", sources.images().get(cover));
                }
            }
            if let Some(taskbar) = &taskbar {
                taskbar.on_event(&event);
            }
            for app_bar in &app_bars {
                app_bar.on_event(&event);
            }
            if let Some(workspaces) = &mut workspaces {
                workspaces.on_event(&event);
            }
            if let Event::Shortcut(shortcut) = &event {
                run_binds(&config.binds, *shortcut, workspaces.as_mut(), &mut app);
            }
            let topic = event.topic();
            app.handle(event);
            if let Some(info) = workspaces.as_mut().and_then(WorkspaceManager::changed_info) {
                app.handle(info);
            }
            if watch_areas && matches!(topic, Topic::Windows | Topic::Workspaces) {
                send_window_areas(&mut areas, &mut app);
            }
        });
        for action in app.pointer_input() {
            perform(action, &sources, workspaces.as_mut());
        }
        if let Some(info) = workspaces.as_mut().and_then(WorkspaceManager::changed_info) {
            app.handle(info);
        }
    })?;
    log::info!("WindUp stopped");
    Ok(())
}

/// Puts the picture at `path` in the store, where it stays as long as WindUp runs.
fn load_picture(path: &Path, images: &ImageStore) -> anyhow::Result<ImageId> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(images.add(Image {
        bytes: bytes.into(),
        // The decoder finds out by itself.
        format: String::new(),
    }))
}

/// Sends where the windows in sight are, when it changed since `last`.
fn send_window_areas(last: &mut Vec<PixelRect>, app: &mut App) {
    let areas = platform::window::areas_in_sight();
    if areas != *last {
        *last = areas.clone();
        app.handle(Event::WindowAreas(areas));
    }
}

/// Runs the actions of every bind on this shortcut, in the config's order.
fn run_binds(
    binds: &[Bind],
    shortcut: Shortcut,
    mut workspaces: Option<&mut WorkspaceManager>,
    app: &mut App,
) {
    for bind in binds.iter().filter(|bind| bind.keys == shortcut) {
        // Consecutive placements are combined into one move: the window is moved
        // asynchronously, so reading its bounds back between two of them would be too early.
        let mut placements = Vec::new();
        for action in &bind.actions {
            if let BindAction::Place(placement) = action {
                placements.push(*placement);
                continue;
            }
            if !placements.is_empty() {
                platform::window::place_focused(&std::mem::take(&mut placements));
            }
            if let BindAction::ToggleBar = action {
                app.toggle_hidden();
                continue;
            }
            let Some(workspaces) = workspaces.as_deref_mut() else {
                log::warn!("bind {}: workspaces need a [workspaces] section", bind.keys);
                continue;
            };
            match action {
                BindAction::Workspace(target) => workspaces.workspace(target.clone()),
                BindAction::MoveToWorkspace { target, follow } => {
                    workspaces.move_to_workspace(target.clone(), *follow)
                }
                BindAction::ToggleSpecial(name) => workspaces.toggle_special(name),
                BindAction::Place(_) | BindAction::ToggleBar => unreachable!("handled above"),
            }
        }
        if !placements.is_empty() {
            platform::window::place_focused(&placements);
        }
    }
}

/// Carries out what a component asked for.
fn perform(action: Action, sources: &Sources, workspaces: Option<&mut WorkspaceManager>) {
    use platform::window;
    use sources::TasksCommand;

    match action {
        Action::Focus(id) => window::focus(id),
        Action::Minimize(id) => window::minimize(id),
        Action::Close(id) => window::close(id),
        Action::CloseAll(ids) => ids.into_iter().for_each(window::close),
        Action::Launch(target) => platform::process::launch(&target),
        Action::Pin(app) => sources.tasks(TasksCommand::Pin(app)),
        Action::Unpin(app) => sources.tasks(TasksCommand::Unpin(app)),
        Action::MovePin { from, to } => sources.tasks(TasksCommand::Move { from, to }),
        Action::Workspace { monitor, number } => {
            if let Some(workspaces) = workspaces {
                workspaces.workspace_on(&monitor, Target::Number(number));
            }
        }
    }
}

/// The monitors `[bar] monitors` names, left to right; every monitor when it names none.
fn bar_monitors(wanted: &[config::MonitorRef]) -> Vec<model::Monitor> {
    let monitors = display::monitors_left_to_right();
    if wanted.is_empty() {
        return monitors;
    }
    monitors
        .iter()
        .enumerate()
        .filter(|(i, monitor)| {
            wanted.iter().any(|w| match w {
                config::MonitorRef::Index(n) => *n as usize == i + 1,
                config::MonitorRef::Name(name) => *name == monitor.name,
            })
        })
        .map(|(_, monitor)| monitor.clone())
        .collect()
}
