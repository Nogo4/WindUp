//! Answers what the page asks for, one request after the other, on a thread of its own: drawing
//! and restarting WindUp would freeze the window.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use anyhow::Context;
use serde::Deserialize;
use serde_json::{Value as Json, json};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windup::config::load;
use windup::model::Monitor;
use windup::platform::display;
use windup::preview::{self, Picture, Popup, Preview, Readings};
use windup::render::{Rect, Screen};
use windup::sources;

use crate::document::{Document, Edit, Insert, Key};
use crate::startup::Startup;
use crate::{dialog, runner};

/// More would not be seen, and takes long to draw.
const MAX_SCALE: f32 = 4.0;

pub struct Request {
    /// `/api`, `/preview`, `/fonts` or `/wallpaper/<number of the monitor>`.
    pub path: String,
    pub body: Vec<u8>,
    pub respond: Box<dyn FnOnce(Response) + Send>,
}

pub struct Response {
    pub kind: &'static str,
    pub body: anyhow::Result<Vec<u8>>,
}

/// What the page can do. Each answers with the new state.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
enum Operation {
    State,
    Edit {
        edits: Vec<Edit>,
        /// The edits of one gesture are undone together.
        gesture: Option<String>,
    },
    Insert(Insert),
    /// Put an entry of a list before the one at `index` in `list`.
    Move {
        from: Vec<Key>,
        list: Vec<Key>,
        index: usize,
    },
    RenameVariable {
        old: String,
        new: String,
    },
    /// Ask for a picture, and write it at this path or in a new entry of `wallpapers`.
    PickPicture {
        path: Option<Vec<Key>>,
        /// The words of the dialog, in the language of the page.
        title: String,
        pictures: String,
    },
    /// The whole file, as typed.
    Text {
        text: String,
        gesture: Option<String>,
    },
    Undo,
    Redo,
    /// Read the file again, and forget the changes.
    Reload,
    /// Save, then start WindUp again with the new config.
    Apply,
    Start,
    Stop,
    Restart,
    /// Whether WindUp starts when the user logs in. Not in the config: it applies at once.
    StartWithWindows {
        on: bool,
    },
}

#[derive(Deserialize)]
struct Drawing {
    /// From 1, left to right.
    monitor: usize,
    /// Pixels per DIP of the monitor.
    scale: f32,
    cpu: u8,
    memory: u8,
    volume: u8,
    playing: bool,
    notification: bool,
    open: Option<Popup>,
    /// Shown without being made: what the pointer is over, what a setting looks like in use.
    #[serde(default)]
    edits: Vec<Edit>,
    insert: Option<Insert>,
}

/// Starts the thread. It ends when the sender is dropped.
pub fn start(config: PathBuf) -> anyhow::Result<Sender<Request>> {
    let document = Document::open(config)?;
    let (sender, requests) = channel();
    std::thread::Builder::new()
        .name("worker".into())
        .spawn(move || run(document, requests))?;
    Ok(sender)
}

fn run(document: Document, requests: Receiver<Request>) {
    // The shell, which reads the icons and the wallpaper, wants a single-threaded apartment.
    if let Err(e) = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok() {
        log::error!("CoInitializeEx: {e}");
    }
    let mut worker = Worker {
        document,
        preview: None,
    };
    for request in requests {
        let response = worker.answer(&request.path, &request.body);
        if let Err(e) = &response.body {
            log::error!("{}: {e:#}", request.path);
        }
        (request.respond)(response);
    }
}

struct Worker {
    document: Document,
    /// Made for the first picture: reading the icons takes a moment.
    preview: Option<Preview>,
}

impl Worker {
    fn answer(&mut self, path: &str, body: &[u8]) -> Response {
        if path == "/preview" {
            return Response {
                kind: "application/octet-stream",
                body: self.draw(body),
            };
        }
        if path == "/fonts" {
            return Response {
                kind: "application/json",
                body: self.fonts(),
            };
        }
        if let Some(number) = path.strip_prefix("/wallpaper/") {
            return Response {
                // The browser finds out by itself which kind of picture it is.
                kind: "image/*",
                body: self.wallpaper(number),
            };
        }
        Response {
            kind: "application/json",
            body: self.operate(body),
        }
    }

    /// The new state, with an `error` if the operation failed.
    fn operate(&mut self, body: &[u8]) -> anyhow::Result<Vec<u8>> {
        let operation = serde_json::from_slice(body).context("reading the request")?;
        let error = self.run(operation).err().map(|e| format!("{e:#}"));
        if let Some(error) = &error {
            log::warn!("{error}");
        }
        let mut state = self.state();
        state["error"] = json!(error);
        Ok(serde_json::to_vec(&state)?)
    }

    fn run(&mut self, operation: Operation) -> anyhow::Result<()> {
        let document = &mut self.document;
        match operation {
            Operation::State => Ok(()),
            Operation::Edit { edits, gesture } => document.edit(&edits, gesture),
            Operation::Insert(Insert { list, index, entry }) => {
                document.insert(&list, index, &entry)
            }
            Operation::Move { from, list, index } => document.relocate(&from, &list, index),
            Operation::RenameVariable { old, new } => document.rename_variable(&old, &new),
            Operation::PickPicture {
                path,
                title,
                pictures,
            } => {
                let Some(file) = dialog::pick_picture(&title, &pictures)? else {
                    return Ok(());
                };
                let file = json!(written_path(&file, &document.folder()));
                match path {
                    Some(path) => document.edit(
                        &[Edit {
                            path,
                            value: Some(file),
                        }],
                        None,
                    ),
                    None => document.insert(
                        &[Key::Name("wallpapers".into())],
                        None,
                        &serde_json::Map::from_iter([("file".into(), file)]),
                    ),
                }
            }
            Operation::Text { text, gesture } => {
                document.write(text, gesture);
                Ok(())
            }
            Operation::Undo => {
                document.undo();
                Ok(())
            }
            Operation::Redo => {
                document.redo();
                Ok(())
            }
            Operation::Reload => {
                *document = Document::open(document.path().to_path_buf())?;
                // The pictures and the pins may have changed too.
                self.preview = None;
                Ok(())
            }
            Operation::Apply => {
                document.save(sources::now())?;
                self.restart().context("saved, but not applied")
            }
            Operation::Start => runner::start(self.document.path()),
            Operation::Stop => runner::stop(),
            Operation::Restart => self.restart(),
            Operation::StartWithWindows { on: true } => {
                Startup::new().turn_on(self.document.path())
            }
            Operation::StartWithWindows { on: false } => Startup::new().turn_off(),
        }
    }

    fn restart(&self) -> anyhow::Result<()> {
        runner::stop()?;
        runner::start(self.document.path())
    }

    fn state(&self) -> Json {
        let document = &self.document;
        let monitors: Vec<Json> = (1..)
            .zip(display::monitors_left_to_right())
            .map(|(number, monitor)| {
                let Rect { width, height, .. } = Screen::of(&monitor).bounds;
                json!({
                    "number": number,
                    "name": monitor.name,
                    "primary": monitor.primary,
                    "width": width,
                    "height": height,
                })
            })
            .collect();
        json!({
            "path": document.path(),
            "text": document.text(),
            "raw": document.raw(),
            "config": document.resolved(),
            "errors": load::parse(document.text()).errors,
            "changes": document.changes(),
            "canUndo": document.can_undo(),
            "canRedo": document.can_redo(),
            "changedOutside": document.changed_outside(),
            "running": runner::is_running(),
            "startsWithWindows": Startup::new().is_on(),
            "monitors": monitors,
        })
    }

    fn draw(&mut self, body: &[u8]) -> anyhow::Result<Vec<u8>> {
        let drawing: Drawing = serde_json::from_slice(body).context("reading the request")?;
        let monitor = monitor(drawing.monitor)?;
        let tried = self
            .document
            .tried(&drawing.edits, drawing.insert.as_ref())
            // Only a preview: what comes from elsewhere, say, is shown as it is.
            .inspect_err(|e| log::debug!("trying: {e:#}"));
        let text = tried.unwrap_or_else(|_| self.document.text().to_owned());
        let readings = Readings {
            cpu: drawing.cpu.min(100),
            memory: drawing.memory.min(100),
            volume: drawing.volume.min(100),
            playing: drawing.playing,
            notification: drawing.notification,
            open: drawing.open,
        };
        let pictures = self.preview()?.draw(
            load::parse(&text),
            drawing.monitor,
            &monitor,
            drawing.scale.clamp(0.1, MAX_SCALE),
            &readings,
        );
        pack(&pictures)
    }

    fn preview(&mut self) -> anyhow::Result<&mut Preview> {
        match &mut self.preview {
            Some(preview) => Ok(preview),
            none => Ok(none.insert(Preview::new(self.document.folder())?)),
        }
    }

    fn fonts(&mut self) -> anyhow::Result<Vec<u8>> {
        Ok(serde_json::to_vec(&self.preview()?.fonts()?)?)
    }

    fn wallpaper(&self, number: &str) -> anyhow::Result<Vec<u8>> {
        let number = number.parse().context("not a monitor")?;
        let config = load::parse(self.document.text()).config;
        let file = preview::wallpaper(&config, &self.document.folder(), number, &monitor(number)?)
            .context("no wallpaper")?;
        std::fs::read(&file).with_context(|| format!("reading {}", file.display()))
    }
}

/// How a file is written in the config: from its folder when it is inside, with `/` that need no
/// escaping.
fn written_path(file: &Path, folder: &Path) -> String {
    let file = file.strip_prefix(folder).unwrap_or(file);
    file.to_string_lossy().replace('\\', "/")
}

fn monitor(number: usize) -> anyhow::Result<Monitor> {
    number
        .checked_sub(1)
        .and_then(|index| display::monitors_left_to_right().into_iter().nth(index))
        .with_context(|| format!("no monitor {number}"))
}

/// The length of a JSON header (4 bytes, little-endian), the header, then the pixels of each
/// picture in its order.
fn pack(pictures: &[Picture]) -> anyhow::Result<Vec<u8>> {
    let rect = |r: Rect| json!([r.x, r.y, r.width, r.height]);
    let header: Vec<Json> = pictures
        .iter()
        .map(|picture| {
            json!({
                "id": picture.id,
                "frame": rect(picture.frame),
                "blocks": picture
                    .blocks
                    .iter()
                    .map(|(path, at)| json!([path, rect(*at)]))
                    .collect::<Vec<_>>(),
                "entrance": picture.entrance.as_ref().map(|slide| json!({
                    "from": slide.from,
                    "duration": slide.duration.as_millis() as u64,
                    "curve": slide.easing.cubic(),
                })),
                "bounds": rect(picture.bounds),
                "size": picture.size,
            })
        })
        .collect();
    let header = serde_json::to_vec(&header)?;
    let mut packed = u32::try_from(header.len())?.to_le_bytes().to_vec();
    packed.extend(header);
    for picture in pictures {
        packed.extend(&picture.pixels);
    }
    Ok(packed)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use windup::render::{AnimatedProperty, Animation, Easing};

    use super::*;

    #[test]
    fn pictures_follow_their_description() {
        let rect = Rect {
            x: 1.0,
            y: 2.0,
            width: 3.0,
            height: 4.0,
        };
        let picture = Picture {
            id: "bar".into(),
            frame: rect,
            blocks: vec![(vec![0, 2], rect)],
            entrance: Some(Animation {
                property: AnimatedProperty::OffsetY,
                from: -60.0,
                to: 0.0,
                duration: Duration::from_millis(250),
                easing: Easing::Linear,
            }),
            bounds: rect,
            size: (1, 1),
            pixels: vec![9, 8, 7, 6],
        };
        let packed = pack(&[picture]).unwrap();
        let length = u32::from_le_bytes(packed[..4].try_into().unwrap()) as usize;
        let header: Json = serde_json::from_slice(&packed[4..4 + length]).unwrap();
        assert_eq!(
            header,
            json!([{
                "id": "bar", "frame": [1.0, 2.0, 3.0, 4.0], "bounds": [1.0, 2.0, 3.0, 4.0],
                "blocks": [[[0, 2], [1.0, 2.0, 3.0, 4.0]]], "size": [1, 1],
                "entrance": { "from": -60.0, "duration": 250, "curve": [0.0, 1.0, 0.0, 0.0] },
            }])
        );
        assert_eq!(packed[4 + length..], [9, 8, 7, 6]);
    }

    #[test]
    fn files_next_to_the_config_are_written_from_there() {
        let folder = Path::new(r"C:\me\windup");
        let written = |file: &str| written_path(Path::new(file), folder);
        assert_eq!(written(r"C:\me\windup\pictures\a.png"), "pictures/a.png");
        assert_eq!(written(r"D:\a.png"), "D:/a.png");
    }

    #[test]
    fn reads_the_operations_of_the_page() {
        let read = |text: &str| serde_json::from_str::<Operation>(text);
        assert!(matches!(
            read(r#"{"op":"edit","edits":[{"path":["cards",0,"radius"],"value":4}]}"#),
            Ok(Operation::Edit { edits, .. })
                if edits[0].path == [Key::Name("cards".into()), Key::Index(0), Key::Name("radius".into())]
        ));
        assert!(matches!(
            read(r#"{"op":"restart"}"#),
            Ok(Operation::Restart)
        ));
        assert!(matches!(
            read(r#"{"op":"pick-picture","path":null,"title":"Choisir","pictures":"Images"}"#),
            Ok(Operation::PickPicture { path: None, title, .. }) if title == "Choisir"
        ));
        assert!(matches!(
            read(r#"{"op":"start-with-windows","on":true}"#),
            Ok(Operation::StartWithWindows { on: true })
        ));
        assert!(read(r#"{"op":"format-disk"}"#).is_err());
    }
}
