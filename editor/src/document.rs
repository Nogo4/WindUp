//! The config file being edited. The text is what counts: every edit changes only what it is
//! about, so the comments, the order and the variables of the user stay.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use serde::Deserialize;
use serde_json::{Map, Value as Json};
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};
use windup::config::load;
use windup::model::LocalTime;

/// How many edits can be undone.
const HISTORY: usize = 200;

/// The tables written as `[bar.tasks]` when they are missing. The others are short, and written
/// as `font = { size = 15 }`.
const BAR_TABLES: [&str; 5] = ["tasks", "workspaces", "autohide", "menu", "tooltip"];

/// One step of the way to a value: a key, or the number of an entry in a list, from 0.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Key {
    Index(usize),
    Name(String),
}

pub struct Document {
    path: PathBuf,
    /// As in the file, or as it will be. Lines end with `\n` only.
    text: String,
    /// What the file had when it was last read or written. `None` without a file.
    saved: Option<String>,
    /// The file ends its lines with `\r\n`.
    crlf: bool,
    undo: Vec<String>,
    redo: Vec<String>,
    /// The gesture of the last edit: those of one gesture are undone together.
    gesture: Option<String>,
}

impl Document {
    pub fn open(path: PathBuf) -> anyhow::Result<Self> {
        let file = read(&path)?;
        let crlf = file.as_ref().is_some_and(|text| text.contains("\r\n"));
        let saved = file.map(|text| text.replace("\r\n", "\n"));
        Ok(Self {
            path,
            text: saved.clone().unwrap_or_default(),
            saved,
            crlf,
            undo: Vec::new(),
            redo: Vec::new(),
            gesture: None,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The folder relative paths start from.
    pub fn folder(&self) -> PathBuf {
        self.path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The file as written, variables and styles not replaced. `None` if it is not valid TOML.
    pub fn raw(&self) -> Option<Json> {
        json(&self.text)
    }

    /// The file with its variables and styles in place.
    pub fn resolved(&self) -> Option<Json> {
        serde_json::to_value(load::resolved(&self.text)?).ok()
    }

    /// How many values differ from the file.
    pub fn changes(&self) -> usize {
        let saved = self.saved.as_deref().unwrap_or_default();
        if saved == self.text {
            return 0;
        }
        match (json(saved), self.raw()) {
            // The rest are comments and spaces, which are worth saving too.
            (Some(before), Some(after)) => differences(&before, &after).max(1),
            _ => 1,
        }
    }

    /// Whether something else has written the file since it was read.
    pub fn changed_outside(&self) -> bool {
        match read(&self.path) {
            Ok(file) => file.map(|text| text.replace("\r\n", "\n")) != self.saved,
            Err(_) => false,
        }
    }

    /// Replaces the whole text.
    pub fn write(&mut self, text: String, gesture: Option<String>) {
        let text = text.replace("\r\n", "\n");
        if text == self.text {
            return;
        }
        let same = gesture.is_some() && gesture == self.gesture;
        let before = std::mem::replace(&mut self.text, text);
        if !same {
            self.undo.push(before);
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.gesture = gesture;
    }

    pub fn undo(&mut self) {
        if let Some(text) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.text, text));
        }
        self.gesture = None;
    }

    pub fn redo(&mut self) {
        if let Some(text) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.text, text));
        }
        self.gesture = None;
    }

    /// Gives the value at `path`, creating the tables on the way.
    pub fn set(
        &mut self,
        path: &[Key],
        value: &Json,
        gesture: Option<String>,
    ) -> anyhow::Result<()> {
        let mut document = self.parse()?;
        let resolved = self.resolved().unwrap_or_default();
        let (last, way) = path.split_last().context("no key to change")?;
        let mut item = document.as_item_mut();
        let mut known = Some(&resolved);
        for (depth, key) in way.iter().enumerate() {
            known = known.and_then(|value| at(value, key));
            item = enter(item, key, known, is_section(&path[..=depth]))?;
        }
        match last {
            Key::Index(_) => {
                let old = step(item, last).context("no such entry")?;
                replace(old, to_value(value)?);
            }
            Key::Name(name) => {
                let table = item.as_table_like_mut().context("not a table")?;
                match table.get_mut(name) {
                    Some(old) if !old.is_none() => replace(old, to_value(value)?),
                    _ => {
                        let new = match value {
                            Json::Object(entries) if is_section(path) => {
                                Item::Table(to_table(entries)?)
                            }
                            _ => Item::Value(to_value(value)?),
                        };
                        table.insert(name, new);
                    }
                }
            }
        }
        self.write(document.to_string(), gesture);
        Ok(())
    }

    /// Adds an entry at the end of a list of the root: `widgets`, `cards`, `wallpapers`.
    pub fn add(&mut self, list: &str, entry: &Map<String, Json>) -> anyhow::Result<()> {
        let mut document = self.parse()?;
        let root = document.as_table_mut();
        match root.get_mut(list) {
            None => {
                let mut entries = ArrayOfTables::new();
                entries.push(to_table(entry)?);
                root.insert(list, Item::ArrayOfTables(entries));
            }
            Some(Item::ArrayOfTables(entries)) => {
                let mut table = to_table(entry)?;
                table.decor_mut().set_prefix("\n");
                entries.push(table);
            }
            Some(Item::Value(Value::Array(entries))) => {
                entries.push(to_value(&Json::Object(entry.clone()))?);
            }
            Some(_) => bail!("`{list}` is not a list"),
        }
        self.write(document.to_string(), None);
        Ok(())
    }

    /// Takes out a key, a section or an entry of a list. Does nothing if it is not there.
    pub fn remove(&mut self, path: &[Key]) -> anyhow::Result<()> {
        let mut document = self.parse()?;
        let (last, way) = path.split_last().context("nothing to remove")?;
        let mut item = document.as_item_mut();
        for key in way {
            match step(item, key) {
                Some(next) => item = next,
                None => return Ok(()),
            }
        }
        let emptied = match (last, item) {
            (Key::Name(name), item) => {
                if let Some(table) = item.as_table_like_mut() {
                    table.remove(name);
                }
                false
            }
            (Key::Index(index), Item::ArrayOfTables(list)) if *index < list.len() => {
                list.remove(*index);
                list.is_empty()
            }
            (Key::Index(index), Item::Value(Value::Array(list))) if *index < list.len() => {
                list.remove(*index);
                false
            }
            _ => return Ok(()),
        };
        self.write(document.to_string(), None);
        if emptied {
            // An empty list of tables has no way to be written: it is already gone.
            self.parse()?;
        }
        Ok(())
    }

    /// Writes the file, after saving a copy of the one it replaces in `backups`, next to it.
    pub fn save(&mut self, now: LocalTime) -> anyhow::Result<()> {
        ensure!(
            json(&self.text).is_some(),
            "the file is not valid TOML: fix it in the File tab first"
        );
        ensure!(
            !self.changed_outside(),
            "{} was changed by something else: reload it first",
            self.path.display()
        );
        if self.saved.as_ref() == Some(&self.text) {
            return Ok(());
        }
        let folder = self.folder();
        std::fs::create_dir_all(&folder)
            .with_context(|| format!("creating {}", folder.display()))?;
        if self.saved.is_some() {
            back_up(&self.path, &folder.join("backups"), now)?;
        }
        // A link stays one: what it leads to is written.
        let target = std::fs::canonicalize(&self.path).unwrap_or_else(|_| self.path.clone());
        let written = match self.crlf {
            true => self.text.replace('\n', "\r\n"),
            false => self.text.clone(),
        };
        // In two steps: a full disk or a crash never leaves half a config.
        let partial = target.with_extension("toml.new");
        std::fs::write(&partial, written)
            .and_then(|()| std::fs::rename(&partial, &target))
            .with_context(|| format!("writing {}", target.display()))?;
        self.saved = Some(self.text.clone());
        Ok(())
    }

    fn parse(&self) -> anyhow::Result<DocumentMut> {
        self.text
            .parse()
            .context("the file is not valid TOML: fix it in the File tab first")
    }
}

fn read(path: &Path) -> anyhow::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// Copies `file` there under its date, unless the same content is already in `backups`.
fn back_up(file: &Path, backups: &Path, now: LocalTime) -> anyhow::Result<()> {
    let content = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    std::fs::create_dir_all(backups).with_context(|| format!("creating {}", backups.display()))?;
    let known = std::fs::read_dir(backups)?
        .flatten()
        .any(|entry| std::fs::read(entry.path()).is_ok_and(|known| known == content));
    if known {
        return Ok(());
    }
    let date = format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        now.year, now.month, now.day, now.hour, now.minute, now.second
    );
    let copy = (0..1000)
        .map(|number| backups.join(format!("{date}-{number:03}.toml")))
        .find(|copy| !copy.exists())
        .context("too many backups")?;
    std::fs::write(&copy, content).with_context(|| format!("writing {}", copy.display()))
}

fn json(text: &str) -> Option<Json> {
    serde_json::to_value(toml::from_str::<toml::Table>(text).ok()?).ok()
}

/// How many values are not the same in both.
fn differences(a: &Json, b: &Json) -> usize {
    match (a, b) {
        (Json::Object(a), Json::Object(b)) => {
            let missing = b.keys().filter(|key| !a.contains_key(*key)).count();
            let changed: usize = a
                .iter()
                .map(|(key, value)| b.get(key).map_or(1, |other| differences(value, other)))
                .sum();
            missing + changed
        }
        (Json::Array(a), Json::Array(b)) if a.iter().chain(b).any(Json::is_object) => {
            let changed: usize = a.iter().zip(b).map(|(a, b)| differences(a, b)).sum();
            changed + a.len().abs_diff(b.len())
        }
        _ => usize::from(a != b),
    }
}

/// Whether the table at `path` gets a header of its own.
fn is_section(path: &[Key]) -> bool {
    match path {
        [Key::Name(_)] => true,
        [Key::Name(bar), Key::Name(name)] => bar == "bar" && BAR_TABLES.contains(&name.as_str()),
        _ => false,
    }
}

fn at<'a>(value: &'a Json, key: &Key) -> Option<&'a Json> {
    match key {
        Key::Index(index) => value.get(index),
        Key::Name(name) => value.get(name),
    }
}

fn step<'a>(item: &'a mut Item, key: &Key) -> Option<&'a mut Item> {
    match key {
        Key::Index(index) => item.get_mut(*index),
        Key::Name(name) => item
            .as_table_like_mut()?
            .get_mut(name)
            .filter(|item| !item.is_none()),
    }
}

/// The table or list at `key`, created if it is missing. `known` is its value once variables and
/// styles are in place.
fn enter<'a>(
    item: &'a mut Item,
    key: &Key,
    known: Option<&Json>,
    section: bool,
) -> anyhow::Result<&'a mut Item> {
    if let Key::Name(name) = key {
        let table = item.as_table_like_mut().context("not a table")?;
        let missing = table.get(name).is_none_or(Item::is_none);
        let plain = table
            .get(name)
            .and_then(Item::as_value)
            .is_some_and(|value| !value.is_array() && !value.is_inline_table());
        if missing {
            // The keys that come from a style are left out: they are combined with these.
            let new = match section {
                true => Item::Table(Table::new()),
                false => Item::Value(InlineTable::new().into()),
            };
            table.insert(name, new);
        } else if plain && let Some(old) = table.get_mut(name) {
            // A variable: written out, to change one of its keys here only.
            let new = match known {
                Some(value @ Json::Object(_)) => to_value(value)?,
                _ => InlineTable::new().into(),
            };
            replace(old, new);
        }
    }
    step(item, key).context("no such entry")
}

/// Changes a value and keeps the spaces and the comment around it.
fn replace(item: &mut Item, mut new: Value) {
    if let Some(old) = item.as_value() {
        *new.decor_mut() = old.decor().clone();
    }
    *item = Item::Value(new);
}

fn to_table(entries: &Map<String, Json>) -> anyhow::Result<Table> {
    let mut table = Table::new();
    for (key, value) in entries {
        table.insert(key, Item::Value(to_value(value)?));
    }
    Ok(table)
}

fn to_value(value: &Json) -> anyhow::Result<Value> {
    Ok(match value {
        Json::Null => bail!("a value is missing"),
        Json::Bool(value) => (*value).into(),
        Json::String(value) => value.into(),
        Json::Number(number) => match number.as_i64() {
            Some(whole) => whole.into(),
            None => number.as_f64().context("not a number")?.into(),
        },
        Json::Array(values) => {
            let mut array = Array::new();
            for value in values {
                array.push(to_value(value)?);
            }
            array.into()
        }
        Json::Object(entries) => {
            let mut table = InlineTable::new();
            for (key, value) in entries {
                table.insert(key, to_value(value)?);
            }
            table.into()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn document(text: &str) -> Document {
        Document {
            path: "windup.toml".into(),
            text: text.into(),
            saved: Some(text.into()),
            crlf: false,
            undo: Vec::new(),
            redo: Vec::new(),
            gesture: None,
        }
    }

    fn path(path: Json) -> Vec<Key> {
        serde_json::from_value(path).unwrap()
    }

    fn set(text: &str, at: Json, value: Json) -> String {
        let mut document = document(text);
        document.set(&path(at), &value, None).unwrap();
        document.text
    }

    /// A folder of its own, gone at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("windup-editor-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn an_edit_leaves_the_rest_as_it_was() {
        let text = "# Mine\n[vars]\nblue = \"#00f\" # sky\n\n[bar]\nheight = 48  # tall\n\n# Next\n[[cards]]\nname = \"a\"\n";
        assert_eq!(
            set(text, json!(["bar", "height"]), json!(60)),
            text.replace("48", "60")
        );
        assert_eq!(
            set(text, json!(["cards", 0, "radius"]), json!(4.5)),
            format!("{text}radius = 4.5\n")
        );
    }

    #[test]
    fn missing_tables_are_created() {
        assert_eq!(set("", json!(["clock"]), json!({})), "[clock]\n");
        assert_eq!(
            set("[clock]\n", json!(["clock", "font", "size"]), json!(20)),
            "[clock]\nfont = { size = 20 }\n"
        );
        let text = set("[bar]\n", json!(["bar", "tasks", "gap"]), json!(2));
        assert!(text.contains("[bar.tasks]\ngap = 2"), "{text}");
    }

    #[test]
    fn a_table_from_a_variable_is_written_out_to_change_one_key() {
        let text = "[vars]\nf = { family = \"Arial\", size = 12 }\n[clock]\nfont = \"$f\"\n";
        let after = json_of(&set(text, json!(["clock", "font", "size"]), json!(20)));
        assert_eq!(
            after["clock"]["font"],
            json!({"family": "Arial", "size": 20})
        );
        assert_eq!(after["vars"]["f"]["size"], json!(12));
    }

    #[test]
    fn a_table_from_a_style_only_gets_the_changed_key() {
        let text = "[styles.a]\nfont = { family = \"Arial\" }\n[clock]\nuse = \"a\"\n";
        let mut document = document(text);
        document
            .set(&path(json!(["clock", "font", "size"])), &json!(20), None)
            .unwrap();
        assert_eq!(
            document.raw().unwrap()["clock"]["font"],
            json!({"size": 20})
        );
        assert_eq!(
            document.resolved().unwrap()["clock"]["font"],
            json!({"family": "Arial", "size": 20})
        );
    }

    fn json_of(text: &str) -> Json {
        json(text).unwrap()
    }

    #[test]
    fn nested_blocks_can_be_reached() {
        let text =
            "[[cards]]\nchildren = [\n    { text = \"a\" }, # first\n    { text = \"b\" },\n]\n";
        assert_eq!(
            set(text, json!(["cards", 0, "children", 1, "text"]), json!("c")),
            text.replace("\"b\"", "\"c\"")
        );
    }

    #[test]
    fn entries_are_added_and_removed() {
        let mut document = document("[[widgets]]\nkind = \"cpu\"\n");
        let entry = json!({"kind": "memory"});
        document.add("widgets", entry.as_object().unwrap()).unwrap();
        assert_eq!(
            document.text,
            "[[widgets]]\nkind = \"cpu\"\n\n[[widgets]]\nkind = \"memory\"\n"
        );
        document.remove(&path(json!(["widgets", 0]))).unwrap();
        assert_eq!(
            document.raw().unwrap(),
            json!({"widgets": [{"kind": "memory"}]})
        );
        document.remove(&path(json!(["widgets", 0]))).unwrap();
        assert_eq!(document.raw().unwrap(), json!({}));
        document.remove(&path(json!(["clock", "radius"]))).unwrap();
        document.add("widgets", entry.as_object().unwrap()).unwrap();
        assert_eq!(document.raw().unwrap()["widgets"][0], entry);
    }

    #[test]
    fn one_gesture_is_undone_at_once() {
        let mut document = document("[bar]\nheight = 48\n");
        let height = path(json!(["bar", "height"]));
        for value in 49..60 {
            document
                .set(&height, &json!(value), Some("drag 1".into()))
                .unwrap();
        }
        document.set(&height, &json!(70), None).unwrap();
        document.undo();
        assert!(document.text.contains("59"));
        document.undo();
        assert!(document.text.contains("48") && !document.can_undo());
        assert_eq!(document.changes(), 0);
        document.redo();
        assert!(document.text.contains("59") && document.can_redo());
    }

    #[test]
    fn counts_the_values_that_changed() {
        let mut document = document("[bar]\nheight = 48\n[[cards]]\nname = \"a\"\n");
        let mut set = |at: Json, value: Json| {
            document.set(&path(at), &value, None).unwrap();
            document.changes()
        };
        assert_eq!(set(json!(["bar", "height"]), json!(50)), 1);
        assert_eq!(set(json!(["bar", "height"]), json!(52)), 1);
        assert_eq!(set(json!(["cards", 0, "radius"]), json!(5)), 2);
        assert_eq!(set(json!(["clock"]), json!({})), 3);
        assert_eq!(set(json!(["bar", "height"]), json!(48)), 2);
    }

    #[test]
    fn a_file_that_is_not_toml_is_neither_edited_nor_saved() {
        let mut document = document("[bar\n");
        assert!(
            document
                .set(&path(json!(["bar", "height"])), &json!(1), None)
                .is_err()
        );
        assert!(document.save(LocalTime::default()).is_err());
        assert_eq!(document.text, "[bar\n");
    }

    #[test]
    fn saving_keeps_a_copy_and_the_line_endings() {
        let folder = Folder::new("save");
        let file = folder.0.join("windup.toml");
        std::fs::write(&file, "[bar]\r\nheight = 48\r\n").unwrap();
        let mut document = Document::open(file.clone()).unwrap();
        let height = path(json!(["bar", "height"]));
        document.set(&height, &json!(60), None).unwrap();
        document.save(LocalTime::default()).unwrap();
        let saved = std::fs::read_to_string(&file).unwrap();
        assert_eq!(saved, "[bar]\r\nheight = 60\r\n");
        assert_eq!(document.changes(), 0);
        let backups = || std::fs::read_dir(folder.0.join("backups")).unwrap().count();
        assert_eq!(backups(), 1);
        // Back to 48, then to 60 again: both are known by then.
        for value in [48, 60, 48] {
            document.set(&height, &json!(value), None).unwrap();
            document.save(LocalTime::default()).unwrap();
        }
        assert_eq!(backups(), 2);
    }

    #[test]
    fn a_file_changed_by_something_else_is_not_overwritten() {
        let folder = Folder::new("outside");
        let file = folder.0.join("windup.toml");
        let mut document = Document::open(file.clone()).unwrap();
        document
            .set(&path(json!(["clock"])), &json!({}), None)
            .unwrap();
        std::fs::write(&file, "[bar]\n").unwrap();
        assert!(document.changed_outside());
        assert!(document.save(LocalTime::default()).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[bar]\n");
    }

    #[test]
    fn the_first_save_creates_the_file() {
        let folder = Folder::new("first");
        let file = folder.0.join("new").join("windup.toml");
        let mut document = Document::open(file.clone()).unwrap();
        assert_eq!(document.changes(), 0);
        document
            .set(&path(json!(["clock"])), &json!({}), None)
            .unwrap();
        document.save(LocalTime::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[clock]\n");
    }
}
