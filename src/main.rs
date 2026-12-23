mod cli;

use std::path::Path;
use std::time::Duration;

use windup::app::App;
use windup::components::Action;
use windup::config::{self, Bind, BindAction, Config, OpenState};
use windup::desktop::Desktop;
use windup::model::{Event, ImageStore, PixelRect, Shortcut, Target, Topic};
use windup::platform::opening::MaximizeOnOpen;
use windup::platform::taskbar::Taskbar;
use windup::platform::wallpaper::Wallpapers;
use windup::platform::workspaces::WorkspaceManager;
use windup::platform::{self, display, instance, message_loop};
use windup::render::Screen;
use windup::render::dcomp::DCompBackend;
use windup::sources::{Sources, SwallowedShortcuts};

/// Everything WindUp changed is put back before it is gone: windows, taskbar, wallpapers.
const STOP_TIMEOUT: Duration = Duration::from_secs(15);

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args = cli::parse(std::env::args().skip(1))?;
    if args.stop {
        let stopped = instance::stop(STOP_TIMEOUT)?;
        log::info!(
            "{}",
            if stopped {
                "WindUp stopped"
            } else {
                "WindUp is not running"
            }
        );
        return Ok(());
    }
    // Before touching any window or the taskbar.
    let instance = instance::SingleInstance::acquire()?;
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
    // Relative paths start from the config's folder, where the pictures of a theme are.
    let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
    // Dropped last, once our windows are gone: Windows tells every window about a new wallpaper,
    // and ours would not answer while `main` waits for it.
    let wallpapers = Wallpapers::start(
        std::mem::take(&mut config.wallpapers),
        folder.clone(),
        display::monitors_left_to_right(),
    );
    let images = ImageStore::default();
    let backend = Box::new(DCompBackend::new(images.clone())?);
    let mut app = App::new(backend, config.launcher.clone());
    // Dropped when `main` returns, like the taskbar: the room kept for the bars is given back.
    let mut desktop = Desktop::new(&mut config, folder, images.clone());
    desktop.show(display::monitors_left_to_right(), &mut app);
    // Bars that go away when a window covers them need to know where the windows are.
    let watch_areas = desktop.watches_windows();
    let mut areas = Vec::new();

    let mut topics = desktop.topics(&app);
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
    let shortcuts = SwallowedShortcuts {
        disabled: config.shortcuts.map(|s| s.disable).unwrap_or_default(),
        bound: config.binds.iter().map(|bind| bind.keys).collect(),
        once: config.launcher.iter().map(|l| l.keys).collect(),
    };
    for shortcut in &shortcuts.disabled {
        log::info!("shortcut disabled: {shortcut}");
    }
    for bind in &config.binds {
        log::info!("bind: {} → {:?}", bind.keys, bind.actions);
    }
    if let Some(launcher) = &config.launcher {
        log::info!("launcher: {}", launcher.keys);
    }
    if !config.binds.is_empty() || config.launcher.is_some() {
        // `Event::Shortcut` comes under this topic.
        topics.insert(Topic::Keyboard);
    }
    // Before the workspaces, which show again what a crash left hidden.
    let mut maximize = config
        .windows
        .as_ref()
        .is_some_and(|windows| windows.open == OpenState::Maximized)
        .then(MaximizeOnOpen::start);
    if maximize.is_some() {
        topics.insert(Topic::Windows);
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
    if let Some(taskbar) = &taskbar {
        taskbar.hide_all();
    }

    if watch_areas {
        send_window_areas(&mut areas, &mut app);
    }

    instance.on_stop(message_loop::quitter())?;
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
            if let Some(maximize) = &mut maximize {
                maximize.on_event(&event);
            }
            if let Some(workspaces) = &mut workspaces {
                workspaces.on_event(&event);
            }
            if let Some(wallpapers) = &wallpapers {
                wallpapers.on_event(&event);
            }
            desktop.on_event(&event, &mut app);
            if let Event::Shortcut(shortcut) = &event {
                run_binds(&config.binds, *shortcut, workspaces.as_mut(), &mut app);
                if config
                    .launcher
                    .as_ref()
                    .is_some_and(|l| l.keys == *shortcut)
                    && let Some(monitor) = platform::window::focused_monitor()
                {
                    app.toggle_launcher(Screen::of(&monitor));
                }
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
    use windup::sources::TasksCommand;

    match action {
        Action::Focus(id) => window::focus(id),
        Action::Minimize(id) => window::minimize(id),
        Action::Close(id) => window::close(id),
        Action::CloseAll(ids) => ids.into_iter().for_each(window::close),
        Action::Launch(target) => platform::process::launch(&target),
        Action::Control(control) => sources.control(control),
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
