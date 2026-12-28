//! An editor pane carried from one window to another with its project (mockups/project-move.html, "Rules: what goes
//! along"): its tabs in order, the active one, each one's cursors, scroll and unsaved text.
//!
//! The window that lets the pane go writes it as JSON ([`EditorView::carry`]); the one that takes it opens every file
//! first ([`open_carried`]) and builds the pane from them ([`EditorView::resume`]) only once all of them opened, so a
//! file that cannot be opened stops the move before anything changed. Unsaved text is laid over the file as one
//! change: an undo goes back to the file as it is on disk. A file whose contents changed since the unsaved text began
//! counts as changed on disk, so a save asks first.

use std::path::PathBuf;

use boltty_edit::Open;
use boltty_editor::{Clock, Editor};
use gpui::Context;
use serde_json::{Value, json};

use super::{EditorView, Tab};

/// One file of a carried pane, opened and as it was.
pub struct CarriedTab {
    pub path: PathBuf,
    pub editor: Editor,
    pub preview: bool,
    outside: bool,
    top: usize,
}

/// What a tab had apart from its file and text.
pub struct Place {
    outside: bool,
    top: usize,
}

impl CarriedTab {
    /// The opened file, and where it was.
    pub fn split(self) -> (Editor, Place) {
        (self.editor, Place { outside: self.outside, top: self.top })
    }
}

/// A carried pane whose files are all open.
pub struct Carried {
    /// At least one tab, in order.
    pub tabs: Vec<CarriedTab>,
    pub active: usize,
    /// The user had hidden the pane.
    pub hidden: bool,
}

/// The SHA-256 of the file at `path`; None when it cannot be read as text.
fn disk_hash(path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|text| boltty_model::sha256_hex(&text))
}

/// One tab as JSON. `disk` is the hash of the file the unsaved text began from, empty when the disk already holds
/// something else, so whatever the other window reads there counts as changed.
fn tab_json(path: &std::path::Path, editor: &mut Editor, preview: bool, outside: bool, top: usize) -> Value {
    let unsaved = editor.dirty();
    let disk = if unsaved && !editor.disk_changed() { disk_hash(path) } else { None };
    json!({
        "path": path,
        "preview": preview,
        "outside": outside,
        "selections": editor.selections(),
        "scroll": top,
        "unsaved": unsaved.then(|| editor.text().to_owned()),
        "disk": disk.unwrap_or_default(),
    })
}

/// Opens one carried tab's file and puts back what it had.
fn open_tab(value: &Value, options: Open) -> Result<CarriedTab, String> {
    let path = value["path"].as_str().map(PathBuf::from).filter(|path| path.is_absolute());
    let path = path.ok_or("a file without a path")?;
    let shown = path.display();
    let mut editor =
        Editor::open_with(&path, options, Clock::system()).map_err(|error| format!("{shown} cannot be opened: {error}"))?;
    if let Some(text) = value["unsaved"].as_str() {
        let same = disk_hash(&path).as_deref() == value["disk"].as_str();
        // The planted `project-undo-many` puts the text back in two changes, so one undo stops halfway.
        if crate::control_record::Faults::from_environment().is("project-undo-many") {
            let half = text.floor_char_boundary(text.len() / 2);
            editor.overlay(&text[..half]);
        }
        if !editor.overlay(text) {
            return Err(format!("{shown} can no longer be changed"));
        }
        if !same {
            editor.latch_disk_change();
        }
    }
    let selections: Vec<(usize, usize)> = value["selections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pair| Some((usize::try_from(pair[0].as_u64()?).ok()?, usize::try_from(pair[1].as_u64()?).ok()?)))
        .collect();
    if !selections.is_empty() {
        editor.set_selections(&selections);
    }
    let outside = value["outside"] == true;
    if outside {
        editor.set_read_only();
    }
    let last = editor.document().line_count().saturating_sub(1);
    let top = value["scroll"].as_u64().and_then(|top| usize::try_from(top).ok()).unwrap_or(0).min(last);
    Ok(CarriedTab { path, editor, preview: value["preview"] == true, outside, top })
}

/// Opens every file of the pane `value` describes, or says which one cannot be opened.
pub fn open_carried(value: &Value, options: Open) -> Result<Carried, String> {
    let tabs = value["tabs"].as_array().filter(|tabs| !tabs.is_empty()).ok_or("an editor without files")?;
    let tabs = tabs.iter().map(|tab| open_tab(tab, options)).collect::<Result<Vec<_>, _>>()?;
    let active = value["active"].as_u64().and_then(|at| usize::try_from(at).ok()).unwrap_or(0).min(tabs.len() - 1);
    Ok(Carried { tabs, active, hidden: value["hidden"] == true })
}

impl EditorView {
    /// The pane as JSON for another window, `hidden` as the window has it. The pane itself is not changed.
    pub fn carry(&mut self, hidden: bool) -> Value {
        let tabs: Vec<Value> = self
            .tabs
            .iter_mut()
            .map(|tab| tab_json(&tab.path, &mut tab.editor, tab.preview, tab.outside, tab.top))
            .collect();
        json!({"hidden": hidden, "active": self.active, "tabs": tabs})
    }

    /// The pane, made with the first carried tab, puts that one where it was (`first`) and takes the `rest`, with
    /// tab `active` in front.
    pub fn resume(&mut self, first: Place, rest: Vec<CarriedTab>, active: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.first_mut() {
            (tab.outside, tab.top) = (first.outside, first.top);
        }
        self.tabs.extend(rest.into_iter().map(|carried| Tab {
            preview: carried.preview,
            outside: carried.outside,
            top: carried.top,
            ..Tab::new(carried.path, carried.editor)
        }));
        self.active = active.min(self.tabs.len().saturating_sub(1));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boltty_edit::NonUtf8;

    const OPTIONS: Open = Open { non_utf8: NonUtf8::Refuse };

    /// A file of the test's own, removed with it.
    struct File(PathBuf);

    impl File {
        fn new(name: &str, text: &str) -> Self {
            let path = std::env::temp_dir().join(format!("boltty-carry-{}-{name}", std::process::id()));
            std::fs::write(&path, text).unwrap();
            Self(path)
        }

        fn open(&self) -> Editor {
            Editor::open_with(&self.0, OPTIONS, Clock::system()).unwrap()
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn pane(tab: &Value) -> Value {
        json!({"hidden": true, "active": 7, "tabs": [tab]})
    }

    #[test]
    fn unsaved_text_the_cursor_and_the_scroll_arrive_and_one_undo_is_the_disk() {
        let file = File::new("unsaved", "one\ntwo\u{e9}\nthree\n");
        let mut editor = file.open();
        // Three changes in three places, which would be three undo steps here.
        editor.set_selections(&[(0, 0)]);
        editor.type_text("A");
        editor.set_selections(&[(9, 9)]);
        editor.type_text("\u{e8}");
        let all = editor.text().to_owned();
        assert_eq!(all, "Aone\ntwo\u{e9}\u{e8}\nthree\n");
        editor.set_selections(&[(2, 5)]);
        let mut carried = open_carried(&pane(&tab_json(&file.0, &mut editor, false, false, 2)), OPTIONS).unwrap();
        // One tab only, so the active one is it whatever the number said.
        assert_eq!((carried.active, carried.hidden, carried.tabs.len()), (0, true, 1));
        let tab = &mut carried.tabs[0];
        assert_eq!((tab.editor.text(), tab.editor.dirty(), tab.top), (all.as_str(), true, 2));
        assert_eq!(tab.editor.selections(), [(2, 5)]);
        assert!(!tab.editor.disk_changed());
        tab.editor.run("Editor: Undo").unwrap();
        assert_eq!((tab.editor.text(), tab.editor.dirty()), ("one\ntwo\u{e9}\nthree\n", false));
    }

    #[test]
    fn a_file_changed_on_disk_meanwhile_counts_as_changed() {
        let file = File::new("changed", "one\n");
        let mut editor = file.open();
        editor.type_text("my ");
        let packed = pane(&tab_json(&file.0, &mut editor, false, false, 0));
        std::fs::write(&file.0, "someone else's\n").unwrap();
        let mut carried = open_carried(&packed, OPTIONS).unwrap();
        let editor = &mut carried.tabs[0].editor;
        assert_eq!(editor.text(), "my one\n");
        assert!(editor.disk_changed() && editor.save().is_err());
        assert_eq!(std::fs::read_to_string(&file.0).unwrap(), "someone else's\n");
        // It had changed before the pane was packed: the same.
        let mut second = file.open();
        second.type_text("x");
        std::fs::write(&file.0, "again\n").unwrap();
        let packed = pane(&tab_json(&file.0, &mut second, false, false, 0));
        assert!(open_carried(&packed, OPTIONS).unwrap().tabs[0].editor.disk_changed());
    }

    #[test]
    fn a_saved_file_is_read_again_and_a_missing_one_stops_it() {
        let file = File::new("saved", "one\n");
        let packed = pane(&tab_json(&file.0, &mut file.open(), true, true, 9));
        assert_eq!(packed["tabs"][0]["unsaved"], Value::Null);
        let carried = open_carried(&packed, OPTIONS).unwrap();
        let tab = &carried.tabs[0];
        // The scroll is kept within the file: "one" and the empty last line are lines 0 and 1.
        assert_eq!((tab.editor.dirty(), tab.preview, tab.outside, tab.top), (false, true, true, 1));
        assert!(tab.editor.document().read_only());
        let path = file.0.clone();
        drop(file);
        let why = open_carried(&packed, OPTIONS).err().unwrap();
        assert!(why.starts_with(&format!("{} cannot be opened: ", path.display())), "{why}");
        assert!(open_carried(&json!({"tabs": []}), OPTIONS).is_err());
        assert!(open_carried(&pane(&json!({"path": "relative.txt"})), OPTIONS).is_err());
    }
}
