//! The config file being edited. The text is what counts: every edit changes only what it is
//! about, so the comments, the order and the variables of the user stay.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use serde::Deserialize;
use serde_json::{Map, Value as Json};
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value};
use windup::config::load;
use windup::model::LocalTime;

const ELSEWHERE: &str = "this comes from a variable or a style: change it there";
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

/// One change: a new value, or `None` to take out the key, the section or the entry.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Edit {
    pub path: Vec<Key>,
    pub value: Option<Json>,
}

/// A new entry of a list, at the end without an `index`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Insert {
    pub list: Vec<Key>,
    pub index: Option<usize>,
    pub entry: Map<String, Json>,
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

    /// Makes several changes at once, or none of them if one fails.
    pub fn edit(&mut self, edits: &[Edit], gesture: Option<String>) -> anyhow::Result<()> {
        let mut document = self.parse()?;
        let resolved = self.resolved().unwrap_or_default();
        for Edit { path, value } in edits {
            match value {
                Some(value) => Self::set(&mut document, &resolved, path, value)?,
                None => Self::remove(&mut document, path)?,
            }
        }
        self.write(document.to_string(), gesture);
        Ok(())
    }

    /// Gives the value at `path`, creating the tables on the way.
    fn set(
        document: &mut DocumentMut,
        resolved: &Json,
        path: &[Key],
        value: &Json,
    ) -> anyhow::Result<()> {
        let (last, way) = path.split_last().context("no key to change")?;
        let mut item = document.as_item_mut();
        let mut known = Some(resolved);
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
        Ok(())
    }

    /// Adds an entry to a list, at the end without an `index`. The list is created if needed.
    pub fn insert(
        &mut self,
        list: &[Key],
        index: Option<usize>,
        entry: &Map<String, Json>,
    ) -> anyhow::Result<()> {
        let mut document = self.parse()?;
        let resolved = self.resolved().unwrap_or_default();
        put(
            &mut document,
            &resolved,
            list,
            index,
            Item::Table(to_table(entry)?),
        )?;
        self.write(document.to_string(), None);
        Ok(())
    }

    /// The text as it would be with these changes, which are not made.
    pub fn tried(&self, edits: &[Edit], insert: Option<&Insert>) -> anyhow::Result<String> {
        let mut document = Self {
            path: self.path.clone(),
            text: self.text.clone(),
            saved: None,
            crlf: self.crlf,
            undo: Vec::new(),
            redo: Vec::new(),
            gesture: None,
        };
        if let Some(Insert { list, index, entry }) = insert {
            document.insert(list, *index, entry)?;
        }
        if !edits.is_empty() {
            document.edit(edits, None)?;
        }
        Ok(document.text)
    }

    /// Moves an entry of a list before the one at `index` of a list, the same or another. Both
    /// places are those from before the move.
    pub fn relocate(&mut self, from: &[Key], list: &[Key], index: usize) -> anyhow::Result<()> {
        ensure!(!list.starts_with(from), "a block cannot go inside itself");
        let Some((Key::Index(old), source)) = from.split_last() else {
            bail!("not an entry of a list");
        };
        let mut document = self.parse()?;
        let resolved = self.resolved().unwrap_or_default();
        let mut item = document.as_item_mut();
        for key in source {
            item = step(item, key).context(ELSEWHERE)?;
        }
        let entry = take(item, *old).context("no such entry")?;
        // The entries after it have moved by one.
        let (mut list, mut index) = (list.to_vec(), index);
        if list == source {
            index -= usize::from(index > *old);
        } else if list.starts_with(source)
            && let Some(Key::Index(next)) = list.get_mut(source.len())
        {
            *next -= usize::from(*next > *old);
        }
        put(&mut document, &resolved, &list, Some(index), entry)?;
        self.write(document.to_string(), None);
        Ok(())
    }

    /// Gives a variable another name, everywhere.
    pub fn rename_variable(&mut self, old: &str, new: &str) -> anyhow::Result<()> {
        let valid = new.starts_with(|c: char| c.is_ascii_alphabetic())
            && new
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
        ensure!(
            valid,
            "a name starts with a letter and has only letters, digits, - and _"
        );
        let mut document = self.parse()?;
        let vars = document
            .get_mut("vars")
            .and_then(Item::as_table_like_mut)
            .context("no variables")?;
        ensure!(!vars.contains_key(new), "`{new}` already exists");
        // In place: the variables keep their order.
        let entries: Vec<(String, Item)> = vars
            .iter()
            .map(|(key, item)| (key.to_owned(), item.clone()))
            .collect();
        ensure!(vars.contains_key(old), "`{old}` does not exist");
        for (key, _) in &entries {
            vars.remove(key);
        }
        for (key, item) in entries {
            vars.insert(if key == old { new } else { &key }, item);
        }
        let mut text = document.to_string();
        for quote in ['"', '\''] {
            for end in [quote, '/'] {
                text = text.replace(
                    &format!("{quote}${old}{end}"),
                    &format!("{quote}${new}{end}"),
                );
            }
        }
        self.write(text, None);
        Ok(())
    }

    /// Takes out a key, a section or an entry of a list. Does nothing if it is not there.
    fn remove(document: &mut DocumentMut, path: &[Key]) -> anyhow::Result<()> {
        let (last, way) = path.split_last().context("nothing to remove")?;
        let mut item = document.as_item_mut();
        for key in way {
            match step(item, key) {
                Some(next) => item = next,
                None => return Ok(()),
            }
        }
        match last {
            Key::Name(name) => {
                if let Some(table) = item.as_table_like_mut() {
                    table.remove(name);
                }
            }
            Key::Index(index) => {
                take(item, *index);
            }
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
            // One entry moved, added or removed is one change, not one for each entry after it.
            let mut added: Vec<&Json> = b.iter().collect();
            let mut gone: Vec<&Json> = Vec::new();
            for entry in a {
                match added.iter().position(|other| *other == entry) {
                    Some(index) => drop(added.remove(index)),
                    None => gone.push(entry),
                }
            }
            if gone.is_empty() && added.is_empty() {
                return usize::from(a != b);
            }
            let changed: usize = gone
                .iter()
                .zip(&added)
                .map(|(a, b)| differences(a, b))
                .sum();
            changed + gone.len().abs_diff(added.len())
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
    step(item, key).context(ELSEWHERE)
}

/// Takes an entry out of a list. `None` if it is not there.
fn take(list: &mut Item, index: usize) -> Option<Item> {
    match list {
        Item::ArrayOfTables(list) if index < list.len() => Some(Item::Table(list.remove(index))),
        Item::Value(Value::Array(list)) if index < list.len() => {
            let last = index + 1 == list.len();
            let mut entry = list.remove(index);
            // Without a comma after it, the last one holds the line break before the `]`.
            if last && let Some(end) = entry.decor().suffix().and_then(|s| s.as_str()) {
                if let Some(before) = index.checked_sub(1).and_then(|i| list.get_mut(i)) {
                    before.decor_mut().set_suffix(end.to_owned());
                }
                entry.decor_mut().set_suffix("");
            }
            Some(Item::Value(entry))
        }
        _ => None,
    }
}

/// Puts an entry in the list at `path`, written the way the list is.
fn put(
    document: &mut DocumentMut,
    resolved: &Json,
    path: &[Key],
    index: Option<usize>,
    entry: Item,
) -> anyhow::Result<()> {
    let (Key::Name(name), way) = path.split_last().context("no list")? else {
        bail!("not a list");
    };
    let mut item = document.as_item_mut();
    let mut known = Some(resolved);
    for (depth, key) in way.iter().enumerate() {
        known = known.and_then(|value| at(value, key));
        item = enter(item, key, known, is_section(&path[..=depth]))?;
    }
    let parent = item.as_table_like_mut().context("not a table")?;
    if parent.get(name).is_none_or(Item::is_none) {
        // What a style gives would be replaced, not added to.
        let elsewhere = known
            .and_then(|value| value.get(name))
            .and_then(Json::as_array)
            .is_some_and(|list| !list.is_empty());
        ensure!(!elsewhere, ELSEWHERE);
        let new = match way {
            [] => Item::ArrayOfTables(ArrayOfTables::new()),
            _ => Item::Value(Array::new().into()),
        };
        parent.insert(name, new);
    }
    match parent.get_mut(name) {
        Some(Item::ArrayOfTables(list)) => {
            let mut table = entry.into_table().ok().context("not a table")?;
            let index = index.unwrap_or(list.len()).min(list.len());
            let bare = table
                .decor()
                .prefix()
                .and_then(|prefix| prefix.as_str())
                .is_none_or(str::is_empty);
            if bare && !(index == 0 && way.is_empty() && list.is_empty()) {
                table.decor_mut().set_prefix("\n");
            }
            list.insert(index, table);
            reorder(list);
        }
        Some(Item::Value(Value::Array(list))) => {
            let mut value = entry.into_value().ok().context("not a value")?;
            let index = index.unwrap_or(list.len()).min(list.len());
            // On a line of its own if the others are.
            let model = list.get(index.min(list.len().saturating_sub(1)));
            let prefix = model
                .and_then(|model| model.decor().prefix()?.as_str())
                .filter(|prefix| prefix.contains('\n'))
                .and_then(|prefix| prefix.rsplit('\n').next())
                .map(|indent| format!("\n{indent}"));
            let own = value
                .decor()
                .prefix()
                .and_then(|prefix| prefix.as_str())
                .is_some_and(|prefix| prefix.contains('#'));
            if !own {
                let space = if index == 0 { "" } else { " " };
                value
                    .decor_mut()
                    .set_prefix(prefix.unwrap_or(space.to_owned()));
            }
            // The line break before the `]` stays at the end.
            if index == list.len()
                && let Some(last) = index.checked_sub(1).and_then(|i| list.get_mut(i))
                && let Some(end) = last.decor().suffix().and_then(|s| s.as_str())
            {
                value.decor_mut().set_suffix(end.to_owned());
                last.decor_mut().set_suffix("");
            }
            list.insert_formatted(index, value);
        }
        _ => bail!(ELSEWHERE),
    }
    Ok(())
}

/// Tables are written by the place they had in the file, not by their order in the list: gives
/// the places of the list to its tables again, in order.
fn reorder(list: &mut ArrayOfTables) {
    fn visit(table: &mut Table, each: &mut dyn FnMut(&mut Table)) {
        each(table);
        for (_, item) in table.iter_mut() {
            match item {
                Item::Table(table) => visit(table, each),
                Item::ArrayOfTables(list) => list.iter_mut().for_each(|table| visit(table, each)),
                _ => {}
            }
        }
    }
    let mut places = Vec::new();
    for table in list.iter_mut() {
        visit(table, &mut |table| places.extend(table.position()));
    }
    places.sort_unstable();
    // New tables have none: they share that of the table before them.
    let mut places = places.into_iter();
    let mut last = places.clone().next();
    for table in list.iter_mut() {
        visit(table, &mut |table| {
            if table.position().is_some() {
                last = places.next();
            }
            table.set_position(last);
        });
    }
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
        change(&mut document, at, Some(value), None);
        document.text
    }

    fn change(document: &mut Document, at: Json, value: Option<Json>, gesture: Option<&str>) {
        let edit = Edit {
            path: path(at),
            value,
        };
        document.edit(&[edit], gesture.map(str::to_owned)).unwrap();
    }

    fn insert(text: &str, list: Json, index: Option<usize>, entry: Json) -> String {
        let mut document = document(text);
        document
            .insert(&path(list), index, entry.as_object().unwrap())
            .unwrap();
        document.text
    }

    fn relocate(text: &str, from: Json, list: Json, index: usize) -> String {
        let mut document = document(text);
        document.relocate(&path(from), &path(list), index).unwrap();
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
        change(
            &mut document,
            json!(["clock", "font", "size"]),
            Some(json!(20)),
            None,
        );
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
        let entry = json!({"kind": "memory"});
        let text = insert(
            "[[widgets]]\nkind = \"cpu\"\n",
            json!(["widgets"]),
            None,
            entry.clone(),
        );
        assert_eq!(
            text,
            "[[widgets]]\nkind = \"cpu\"\n\n[[widgets]]\nkind = \"memory\"\n"
        );
        let mut document = document(&text);
        change(&mut document, json!(["widgets", 0]), None, None);
        assert_eq!(
            document.raw().unwrap(),
            json!({"widgets": [{"kind": "memory"}]})
        );
        change(&mut document, json!(["widgets", 0]), None, None);
        assert_eq!(document.raw().unwrap(), json!({}));
        change(&mut document, json!(["clock", "radius"]), None, None);
        let text = insert(&document.text, json!(["widgets"]), None, entry.clone());
        assert_eq!(json_of(&text)["widgets"][0], entry);
    }

    const BLOCKS: &str = "[[cards]]\nchildren = [\n    { text = \"a\" }, # first\n    \
                          { children = [{ text = \"b\" }] }\n]\n";

    #[test]
    fn blocks_are_added_on_a_line_of_their_own() {
        let entry = json!({"text": "n"});
        assert_eq!(
            insert(
                BLOCKS,
                json!(["cards", 0, "children"]),
                Some(0),
                entry.clone()
            ),
            BLOCKS.replace(
                "[\n    { text = \"a\"",
                "[\n    { text = \"n\" },\n    { text = \"a\""
            )
        );
        assert_eq!(
            insert(BLOCKS, json!(["cards", 0, "children"]), None, entry.clone()),
            BLOCKS.replace("}] }\n]", "}] },\n    { text = \"n\" }\n]")
        );
        let list = json!(["cards", 0, "children", 1, "children"]);
        assert_eq!(
            insert(BLOCKS, list, None, entry.clone()),
            BLOCKS.replace("\"b\" }", "\"b\" }, { text = \"n\" }")
        );
        let text = insert(
            "[[cards]]\n",
            json!(["cards", 0, "children"]),
            None,
            entry.clone(),
        );
        assert_eq!(json_of(&text)["cards"][0]["children"], json!([entry]));
    }

    #[test]
    fn blocks_move_in_their_list_and_to_others() {
        let children = |text: &str| json_of(text)["cards"][0]["children"].clone();
        let (a, b) = (json!({"text": "a"}), json!({"text": "b"}));
        let root = json!(["cards", 0, "children"]);
        // Both ways; an index is that of before the move.
        let swapped = json!([{"children": [&b]}, &a]);
        let moved = relocate(BLOCKS, json!(["cards", 0, "children", 0]), root.clone(), 2);
        assert_eq!(children(&moved), swapped);
        let moved = relocate(BLOCKS, json!(["cards", 0, "children", 1]), root.clone(), 0);
        assert_eq!(children(&moved), swapped);
        assert!(moved.contains("# first"));
        // Into the group, which comes first once the other is gone.
        let inside = json!(["cards", 0, "children", 1, "children"]);
        let moved = relocate(
            BLOCKS,
            json!(["cards", 0, "children", 0]),
            inside.clone(),
            1,
        );
        assert_eq!(children(&moved), json!([{"children": [&b, &a]}]));
        // And out of it.
        let moved = relocate(
            BLOCKS,
            json!(["cards", 0, "children", 1, "children", 0]),
            root,
            0,
        );
        assert_eq!(children(&moved), json!([&b, &a, {"children": []}]));
        // Not into itself.
        let mut document = document(BLOCKS);
        let group = path(json!(["cards", 0, "children", 1]));
        assert!(document.relocate(&group, &path(inside), 0).is_err());
        assert_eq!(document.text, BLOCKS);
    }

    #[test]
    fn tables_move_with_what_is_under_them() {
        let text = "[[cards]]\nname = \"a\"\n\n[[cards.children]]\ntext = \"1\"\n\n\
                    [[cards.children]]\ntext = \"2\"\n\n# The other\n[[cards]]\nname = \"b\"\n\n\
                    [bar]\nheight = 40\n";
        let moved = relocate(text, json!(["cards", 1]), json!(["cards"]), 0);
        let after = json_of(&moved);
        assert_eq!(after["cards"][0]["name"], "b");
        assert_eq!(
            after["cards"][1]["children"],
            json!([{"text": "1"}, {"text": "2"}])
        );
        assert!(moved.contains("# The other\n[[cards]]\nname = \"b\""));
        assert!(moved.ends_with("[bar]\nheight = 40\n"), "{moved}");
        let moved = relocate(
            text,
            json!(["cards", 0, "children", 1]),
            json!(["cards", 0, "children"]),
            0,
        );
        assert_eq!(
            json_of(&moved)["cards"][0]["children"],
            json!([{"text": "2"}, {"text": "1"}])
        );
        // From a list of tables to one between brackets.
        let moved = relocate(
            &format!("{text}[[cards]]\nchildren = [{{ text = \"3\" }}]\n"),
            json!(["cards", 0, "children", 0]),
            json!(["cards", 2, "children"]),
            0,
        );
        assert_eq!(
            json_of(&moved)["cards"][2]["children"],
            json!([{"text": "1"}, {"text": "3"}])
        );
        let added = insert(text, json!(["cards"]), Some(0), json!({"name": "n"}));
        assert_eq!(json_of(&added)["cards"][0]["name"], "n");
        assert_eq!(json_of(&added)["cards"][1]["children"][0]["text"], "1");
    }

    #[test]
    fn a_list_from_a_style_is_not_replaced() {
        let mut document =
            document("[styles.a]\nchildren = [{ text = \"a\" }]\n[[cards]]\nuse = \"a\"\n");
        let list = path(json!(["cards", 0, "children"]));
        assert!(document.insert(&list, None, &Map::new()).is_err());
        let mut inner = list.clone();
        inner.extend([Key::Index(0), Key::Name("text".into())]);
        let edit = Edit {
            path: inner,
            value: Some(json!("b")),
        };
        assert!(document.edit(&[edit], None).is_err());
        assert!(!document.can_undo());
    }

    #[test]
    fn variables_are_renamed_everywhere() {
        let mut document = document(
            "[vars]\nblue = \"#00f\" # sky\nblueish = \"$blue/50\"\n[bar]\nbackground = '$blue'\n",
        );
        document.rename_variable("blue", "sea").unwrap();
        assert_eq!(
            document.text,
            "[vars]\nsea = \"#00f\" # sky\nblueish = \"$sea/50\"\n[bar]\nbackground = '$sea'\n"
        );
        assert!(document.rename_variable("sea", "blueish").is_err());
        assert!(document.rename_variable("sea", "2 seas").is_err());
        assert!(document.rename_variable("gone", "here").is_err());
    }

    #[test]
    fn several_edits_are_one_step() {
        let mut document = document("[clock]\nmargin = 4\n");
        let edits: Vec<Edit> = serde_json::from_value(json!([
            {"path": ["clock", "position"], "value": "top-left"},
            {"path": ["clock", "offset"], "value": [3, 4]},
            {"path": ["clock", "margin"], "value": null},
        ]))
        .unwrap();
        document.edit(&edits, None).unwrap();
        assert_eq!(
            document.raw().unwrap()["clock"],
            json!({"position": "top-left", "offset": [3, 4]})
        );
        document.undo();
        assert_eq!(document.changes(), 0);
    }

    #[test]
    fn one_gesture_is_undone_at_once() {
        let mut document = document("[bar]\nheight = 48\n");
        let height = json!(["bar", "height"]);
        for value in 49..60 {
            change(
                &mut document,
                height.clone(),
                Some(json!(value)),
                Some("drag 1"),
            );
        }
        change(&mut document, height, Some(json!(70)), None);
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
            change(&mut document, at, Some(value), None);
            document.changes()
        };
        assert_eq!(set(json!(["bar", "height"]), json!(50)), 1);
        assert_eq!(set(json!(["bar", "height"]), json!(52)), 1);
        assert_eq!(set(json!(["cards", 0, "radius"]), json!(5)), 2);
        assert_eq!(set(json!(["clock"]), json!({})), 3);
        assert_eq!(set(json!(["bar", "height"]), json!(48)), 2);
    }

    #[test]
    fn trying_changes_nothing() {
        let document = document("[bar]\nheight = 48 # tall\n");
        let edits: Vec<Edit> =
            serde_json::from_value(json!([{ "path": ["bar", "height"], "value": 60 }])).unwrap();
        let insert: Insert =
            serde_json::from_value(json!({ "list": ["widgets"], "entry": { "kind": "cpu" } }))
                .unwrap();
        let tried = document.tried(&edits, Some(&insert)).unwrap();
        assert!(tried.contains("height = 60 # tall") && tried.contains("[[widgets]]"));
        assert_eq!(document.text(), "[bar]\nheight = 48 # tall\n");
        assert_eq!((document.can_undo(), document.changes()), (false, 0));
    }

    #[test]
    fn counts_an_entry_that_moves_once() {
        let entry = |name: &str| json!({ "name": name, "radius": 4, "gap": 2 });
        let [a, b, c] = ["a", "b", "c"].map(entry);
        let count = |after: Json| differences(&json!([a, b, c]), &after);
        assert_eq!(count(json!([a, b, c])), 0);
        assert_eq!(count(json!([c, a, b])), 1);
        assert_eq!(count(json!([b, c])), 1);
        assert_eq!(count(json!([entry("new"), a, b, c])), 1);
        assert_eq!(
            count(json!([a, { "name": "b", "radius": 9, "gap": 2 }, c])),
            1
        );
    }

    #[test]
    fn a_file_that_is_not_toml_is_neither_edited_nor_saved() {
        let mut document = document("[bar\n");
        let edit = Edit {
            path: path(json!(["bar", "height"])),
            value: Some(json!(1)),
        };
        assert!(document.edit(&[edit], None).is_err());
        assert!(document.save(LocalTime::default()).is_err());
        assert_eq!(document.text, "[bar\n");
    }

    #[test]
    fn saving_keeps_a_copy_and_the_line_endings() {
        let folder = Folder::new("save");
        let file = folder.0.join("windup.toml");
        std::fs::write(&file, "[bar]\r\nheight = 48\r\n").unwrap();
        let mut document = Document::open(file.clone()).unwrap();
        let height = json!(["bar", "height"]);
        change(&mut document, height.clone(), Some(json!(60)), None);
        document.save(LocalTime::default()).unwrap();
        let saved = std::fs::read_to_string(&file).unwrap();
        assert_eq!(saved, "[bar]\r\nheight = 60\r\n");
        assert_eq!(document.changes(), 0);
        let backups = || std::fs::read_dir(folder.0.join("backups")).unwrap().count();
        assert_eq!(backups(), 1);
        // Back to 48, then to 60 again: both are known by then.
        for value in [48, 60, 48] {
            change(&mut document, height.clone(), Some(json!(value)), None);
            document.save(LocalTime::default()).unwrap();
        }
        assert_eq!(backups(), 2);
    }

    #[test]
    fn a_file_changed_by_something_else_is_not_overwritten() {
        let folder = Folder::new("outside");
        let file = folder.0.join("windup.toml");
        let mut document = Document::open(file.clone()).unwrap();
        change(&mut document, json!(["clock"]), Some(json!({})), None);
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
        change(&mut document, json!(["clock"]), Some(json!({})), None);
        document.save(LocalTime::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[clock]\n");
    }
}
