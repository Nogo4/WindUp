//! The editor of WindUp: a window whose page shows the config as it will look, and changes it.
//!
//! The page (`ui/`) only draws the interface. Everything it knows and does goes through
//! `worker`, which holds the file.

#![windows_subsystem = "windows"]

mod dialog;
mod document;
mod runner;
mod startup;
mod worker;

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use anyhow::{Context, bail};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::{Icon, ResizeDirection, Window, WindowBuilder};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};
use windup::config;
use windup::platform::display;
use wry::http::{self, StatusCode, header};
use wry::{NewWindowResponse, RequestAsyncResponder, WebContext, WebViewBuilder};

use worker::{Request, Response};

const ORIGIN: &str = "http://windup.localhost/";
/// The logo, 64 × 64 pixels, as red, green, blue, alpha.
const ICON: &[u8] = include_bytes!("../ui/icon.rgba");

/// What the page asks of the window, which has no title bar of its own.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Command {
    Drag,
    Resize(ResizeDirection),
    Minimize,
    Maximize,
    /// The user was asked about closing, and prefers to go on.
    Stay,
    Quit,
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    if let Err(e) = run() {
        log::error!("{e:#}");
        let text = HSTRING::from(format!("{e:#}"));
        unsafe { MessageBoxW(None, &text, w!("WindUp Editor"), MB_OK | MB_ICONERROR) };
    }
}

fn run() -> anyhow::Result<()> {
    let Args { config, start } = parse(std::env::args().skip(1))?;
    if start {
        // Before the mutex: the editor is not open.
        return if runner::is_running() {
            Ok(())
        } else {
            runner::start(&config)
        };
    }
    hold_mutex();
    display::init_dpi_awareness();
    let requests = worker::start(config)?;

    let events = EventLoopBuilder::<Command>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("WindUp Editor")
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .with_min_inner_size(LogicalSize::new(960.0, 620.0))
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_window_icon(Icon::from_rgba(ICON.to_vec(), 64, 64).ok())
        .build(&events)
        .context("creating the window")?;
    let mut context = WebContext::new(Some(runner::data_folder()?.join("editor")));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_asynchronous_custom_protocol("windup".into(), move |_, request, responder| {
            serve(&requests, request, responder)
        })
        .with_ipc_handler(forward(events.create_proxy()))
        .with_navigation_handler(|url| url.starts_with(ORIGIN))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_hotkeys_zoom(false)
        .with_devtools(cfg!(debug_assertions))
        .with_background_color((0x0a, 0x1a, 0x36, 0xff))
        .with_url(ORIGIN)
        .build(&window)
        .context("WebView2, which Windows 11 includes, did not start")?;

    let mut closing = false;
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Command::Quit) => *flow = ControlFlow::Exit,
            Event::UserEvent(Command::Stay) => closing = false,
            Event::UserEvent(command) => control(&window, command),
            // Alt+F4 or the taskbar. The page asks about the changes that are not applied; asked
            // a second time, the page may be stuck.
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if closing || view.evaluate_script("askToClose()").is_err() {
                    *flow = ControlFlow::Exit;
                }
                closing = true;
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                let script = format!(
                    "document.documentElement.classList.toggle('maximized', {})",
                    window.is_maximized()
                );
                let _ = view.evaluate_script(&script);
            }
            _ => {}
        }
    })
}

/// Tells the installer that the editor is open (`AppMutex` in `installer/windup.iss`). Never closed:
/// Windows does it when the program ends.
fn hold_mutex() {
    if let Err(e) = unsafe { CreateMutexW(None, false, w!("Local\\WindUp.Editor")) } {
        log::warn!("CreateMutexW: {e}");
    }
}

struct Args {
    config: PathBuf,
    /// Start WindUp without opening the editor, see `startup`.
    start: bool,
}

fn parse(mut args: impl Iterator<Item = String>) -> anyhow::Result<Args> {
    let mut config = None;
    let mut start = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => {
                let path = args.next().context("--config needs a path")?;
                // WindUp may start in another folder.
                config = Some(std::path::absolute(path)?);
            }
            "--start" => start = true,
            other => bail!(
                "unknown argument `{other}` (usage: windup-editor [--config <path>] [--start])"
            ),
        }
    }
    Ok(Args {
        config: config.map_or_else(config::default_path, Ok)?,
        start,
    })
}

fn control(window: &Window, command: Command) {
    let result = match command {
        Command::Drag => window.drag_window(),
        Command::Resize(direction) => window.drag_resize_window(direction),
        Command::Minimize => {
            window.set_minimized(true);
            Ok(())
        }
        Command::Maximize => {
            window.set_maximized(!window.is_maximized());
            Ok(())
        }
        Command::Stay | Command::Quit => Ok(()),
    };
    if let Err(e) = result {
        log::warn!("{command:?}: {e}");
    }
}

fn forward(proxy: EventLoopProxy<Command>) -> impl Fn(http::Request<String>) {
    move |request| match command(request.body()) {
        Some(command) => {
            let _ = proxy.send_event(command);
        }
        None => log::warn!("unknown command {}", request.body()),
    }
}

fn command(name: &str) -> Option<Command> {
    use ResizeDirection::*;
    Some(match name {
        "drag" => Command::Drag,
        "minimize" => Command::Minimize,
        "maximize" => Command::Maximize,
        "stay" => Command::Stay,
        "quit" => Command::Quit,
        "resize-n" => Command::Resize(North),
        "resize-s" => Command::Resize(South),
        "resize-e" => Command::Resize(East),
        "resize-w" => Command::Resize(West),
        "resize-ne" => Command::Resize(NorthEast),
        "resize-nw" => Command::Resize(NorthWest),
        "resize-se" => Command::Resize(SouthEast),
        "resize-sw" => Command::Resize(SouthWest),
        _ => return None,
    })
}

/// The files of the page are in the program; the rest is up to the worker.
fn serve(
    requests: &Sender<Request>,
    request: http::Request<Vec<u8>>,
    responder: RequestAsyncResponder,
) {
    let path = request.uri().path().to_owned();
    if let Some((kind, bytes)) = file(&path) {
        return responder.respond(response(StatusCode::OK, kind, bytes.to_vec()));
    }
    let known =
        matches!(path.as_str(), "/api" | "/preview" | "/fonts") || path.starts_with("/wallpaper/");
    if !known {
        return responder.respond(response(StatusCode::NOT_FOUND, "text/plain", Vec::new()));
    }
    let request = Request {
        path,
        body: request.into_body(),
        respond: Box::new(move |Response { kind, body }| {
            responder.respond(match body {
                Ok(bytes) => response(StatusCode::OK, kind, bytes),
                Err(e) => response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "text/plain; charset=utf-8",
                    format!("{e:#}").into_bytes(),
                ),
            })
        }),
    };
    if requests.send(request).is_err() {
        log::error!("the worker is gone");
    }
}

fn response(status: StatusCode, kind: &str, body: Vec<u8>) -> http::Response<Vec<u8>> {
    let mut response = http::Response::new(body);
    *response.status_mut() = status;
    if let Ok(kind) = kind.parse() {
        response.headers_mut().insert(header::CONTENT_TYPE, kind);
    }
    let no_store = header::HeaderValue::from_static("no-store");
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, no_store);
    response
}

const SCRIPT: &str = "text/javascript; charset=utf-8";

fn file(path: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match path {
        "/" => (
            "text/html; charset=utf-8",
            include_bytes!("../ui/index.html"),
        ),
        "/style.css" => ("text/css; charset=utf-8", include_bytes!("../ui/style.css")),
        "/app.js" => (SCRIPT, include_bytes!("../ui/app.js")),
        "/canvas.js" => (SCRIPT, include_bytes!("../ui/canvas.js")),
        "/controls.js" => (SCRIPT, include_bytes!("../ui/controls.js")),
        "/core.js" => (SCRIPT, include_bytes!("../ui/core.js")),
        "/elements.js" => (SCRIPT, include_bytes!("../ui/elements.js")),
        "/fields.js" => (SCRIPT, include_bytes!("../ui/fields.js")),
        "/i18n.js" => (SCRIPT, include_bytes!("../ui/i18n.js")),
        "/tree.js" => (SCRIPT, include_bytes!("../ui/tree.js")),
        "/lang/fr.json" => ("application/json", include_bytes!("../ui/lang/fr.json")),
        "/logo.png" => ("image/png", include_bytes!("../../assets/logo.png")),
        "/fonts/hanken-grotesk.woff2" => (
            "font/woff2",
            include_bytes!("../ui/fonts/hanken-grotesk.woff2"),
        ),
        "/fonts/material-symbols.woff2" => (
            "font/woff2",
            include_bytes!("../ui/fonts/material-symbols.woff2"),
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::Value as Json;

    use super::*;

    const SCRIPTS: [&str; 8] = [
        "app", "canvas", "controls", "core", "elements", "fields", "i18n", "tree",
    ];

    fn text(path: &str) -> &'static str {
        std::str::from_utf8(file(path).expect(path).1).unwrap()
    }

    /// The codes in `LANGUAGES` of `i18n.js`, without English, which needs no file.
    fn languages() -> Vec<&'static str> {
        let list = text("/i18n.js").split("LANGUAGES = {").nth(1).unwrap();
        let list = list.split('}').next().unwrap();
        let codes = list.split(',').map(|each| each.split(':').next().unwrap());
        codes.map(str::trim).filter(|code| *code != "en").collect()
    }

    fn translations(code: &str) -> serde_json::Map<String, Json> {
        serde_json::from_str(text(&format!("/lang/{code}.json"))).unwrap()
    }

    /// The texts between double quotes, outside of the comments that take a whole line.
    fn quoted(script: &str) -> Vec<&str> {
        script
            .lines()
            .filter(|line| !["//", "/*", "*"].iter().any(|c| line.trim().starts_with(c)))
            .flat_map(|line| line.split('"').skip(1).step_by(2))
            .collect()
    }

    /// The `{names}` in a text.
    fn names(text: &str) -> BTreeSet<&str> {
        let parts = text.split('{').skip(1);
        parts
            .filter_map(|part| Some(part.split_once('}')?.0))
            .collect()
    }

    #[test]
    fn reads_the_command_line() {
        let read = |args: &[&str]| parse(args.iter().map(|arg| arg.to_string()));
        let args = read(&["--config", "a.toml"]).unwrap();
        assert!(args.config.is_absolute() && !args.start);
        let args = read(&["--start", "--config", "a.toml"]).unwrap();
        assert!(args.config.ends_with("a.toml") && args.start);
        assert!(!read(&[]).unwrap().start);
        assert!(read(&["--config"]).is_err());
        assert!(read(&["a.toml"]).is_err());
    }

    #[test]
    fn knows_the_commands_of_the_page() {
        assert_eq!(command("drag"), Some(Command::Drag));
        assert_eq!(
            command("resize-se"),
            Some(Command::Resize(ResizeDirection::SouthEast))
        );
        assert_eq!(command("format"), None);
    }

    #[test]
    fn the_page_is_in_the_program() {
        for path in ["/", "/app.js", "/style.css", "/logo.png"] {
            assert!(file(path).is_some_and(|(_, bytes)| !bytes.is_empty()));
        }
        // Every script that another one asks for.
        for name in SCRIPTS {
            for import in text(&format!("/{name}.js")).split("from \"./").skip(1) {
                let asked = import.split('"').next().unwrap();
                assert!(file(&format!("/{asked}")).is_some(), "{name}: {asked}");
            }
        }
        assert!(file("/../Cargo.toml").is_none());
    }

    #[test]
    fn every_text_is_translated() {
        // What `fields.js` holds is translated where it is shown. These are values of the config.
        let values = [
            "C",
            "Segoe Fluent Icons",
            "Segoe UI",
            "Search apps",
            "Win+A",
        ];
        let mut texts: BTreeSet<&str> = quoted(text("/fields.js"))
            .into_iter()
            .filter(|text| text.contains([' ', '|']) || text.starts_with(char::is_uppercase))
            .filter(|text| !values.contains(text))
            .collect();
        for script in SCRIPTS {
            let script = text(&format!("/{script}.js"));
            for (start, _) in script.match_indices("t(\"") {
                let before = script[..start].chars().next_back();
                if !before.is_some_and(|c| c.is_alphanumeric() || c == '.') {
                    texts.insert(script[start + 3..].split('"').next().unwrap());
                }
            }
            for call in script.split("plural(").skip(1) {
                // The second text, for several, is the key.
                if let Some(several) = quoted(call.split(')').next().unwrap()).get(1) {
                    texts.insert(several);
                }
            }
        }
        assert!(texts.len() > 200, "{} texts found", texts.len());
        assert!(!languages().is_empty());
        for code in languages() {
            let known = translations(code);
            let missing: Vec<_> = texts.iter().filter(|t| !known.contains_key(**t)).collect();
            assert!(missing.is_empty(), "{code}: {missing:?}");
        }
    }

    #[test]
    fn translations_match_their_text() {
        let page: String = SCRIPTS
            .iter()
            .map(|name| text(&format!("/{name}.js")))
            .collect();
        for code in languages() {
            for (key, translation) in translations(code) {
                let forms: Vec<&str> = match &translation {
                    Json::Object(forms) => {
                        assert!(forms.contains_key("other"), "{code}: {key}");
                        forms.values().filter_map(Json::as_str).collect()
                    }
                    one => one.as_str().into_iter().collect(),
                };
                assert!(!forms.is_empty(), "{code}: {key}");
                for form in forms {
                    assert_eq!(names(form), names(&key), "{code}: {key}");
                }
                // The first letter is put in capitals for some choices: `row` shows as "Row".
                let lower = key.to_lowercase();
                let used = page.contains(&format!("\"{key}\""))
                    || text("/").contains(&key)
                    || text("/fields.js").contains(&format!("\"{lower}\""));
                assert!(used, "{code}: nothing shows {key:?} anymore");
            }
        }
    }
}
