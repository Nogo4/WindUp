mod app;
mod cli;
mod components;
mod config;
mod model;
mod platform;
mod render;
mod sources;

use app::App;
use components::Action;
use components::bar::Bar;
use components::clock::Clock;
use components::notifications::Notifications;
use config::Config;
use model::{Event, ImageStore, Topic};
use platform::taskbar::Taskbar;
use platform::{display, message_loop};
use render::dcomp::DCompBackend;
use sources::Sources;

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args = cli::parse(std::env::args().skip(1))?;
    let path = match args.config {
        Some(path) => path,
        None => config::default_path()?,
    };
    let config = match config::load(&path)? {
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
    if let Some(bar) = config.bar {
        let bar = Bar::component(bar, screen);
        app.mount(bar, screen)?;
    }
    if let Some(clock) = config.clock {
        let clock = Clock::component(clock, app.backend())?;
        app.mount(clock, screen)?;
    }
    if let Some(notifications) = config.notifications {
        let notifications = Notifications::component(notifications, app.backend())?;
        app.mount(notifications, screen)?;
    }

    let mut topics = app.topics();
    // Dropped when `main` returns, which shows the taskbar again whatever the way out (Ctrl+C,
    // error, panic).
    let taskbar = config
        .hide
        .as_ref()
        .is_some_and(|hide| hide.taskbar)
        .then(Taskbar::hide);
    if taskbar.is_some() {
        // Windows: the taskbar being shown again; Session: Explorer restarting.
        topics.extend([Topic::Windows, Topic::Session]);
    }
    if args.watch_events {
        topics.extend(Topic::ALL);
    }
    let disabled_shortcuts = config.shortcuts.map(|s| s.disable).unwrap_or_default();
    for shortcut in &disabled_shortcuts {
        log::info!("shortcut disabled: {shortcut}");
    }
    // The pins are kept next to the config: they are the user's, like the config.
    let pins = path.with_file_name("pins.toml");
    let sources = Sources::start(&topics, disabled_shortcuts, images, pins)?;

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
            app.handle(event);
        });
        for action in app.pointer_input() {
            perform(action, &sources);
        }
    })?;
    log::info!("WindUp stopped");
    Ok(())
}

/// Carries out what a component asked for.
fn perform(action: Action, sources: &Sources) {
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
        Action::Menu(items) => {
            let labels: Vec<String> = items.iter().map(|item| item.label.clone()).collect();
            let chosen = platform::menu::show(&labels);
            sources.rewake();
            if let Some(item) = chosen.and_then(|i| items.into_iter().nth(i)) {
                perform(item.action, sources);
            }
        }
    }
}
